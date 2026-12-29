/*
 * gcl_nvcuda.c Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р Р†РІР‚С›РЎС›Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р В РІР‚В Р В Р’В Р Р†Р вЂљРЎв„ўР В Р вЂ Р Р†Р вЂљРЎвЂєР РЋРЎвЂєР В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р Р†РІР‚С›РЎС›Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р’В Р Р†Р вЂљР’В Р В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р РЋРІвЂћСћР В Р’В Р В РІР‚В Р В Р вЂ Р В РІР‚С™Р РЋРІР‚С”Р В Р Р‹Р РЋРІР‚С”Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р В РІР‚В Р В Р’В Р Р†Р вЂљРЎв„ўР В Р вЂ Р Р†Р вЂљРЎвЂєР РЋРЎвЂєР В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р Р†РІР‚С›РЎС›Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р Р†РІР‚С›РЎС›Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р В РІР‚В Р В Р’В Р Р†Р вЂљРЎв„ўР В Р вЂ Р Р†Р вЂљРЎвЂєР РЋРЎвЂєР В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р Р†РІР‚С›РЎС›Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р В РІР‚В Р В Р’В Р Р†Р вЂљРЎв„ўР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р’В Р Р†Р вЂљР’В Р В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р РЋРІвЂћСћР В Р’В Р В Р вЂ№Р В Р вЂ Р Р†Р вЂљРЎвЂєР РЋРЎвЂєР В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р В РІР‚В Р В Р’В Р Р†Р вЂљРЎв„ўР В Р вЂ Р Р†Р вЂљРЎвЂєР РЋРЎвЂєР В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р Р†РІР‚С›РЎС›Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р Р†РІР‚С›РЎС›Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р В РІР‚В Р В Р’В Р Р†Р вЂљРЎв„ўР В Р вЂ Р Р†Р вЂљРЎвЂєР РЋРЎвЂєР В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р Р†РІР‚С›РЎС›Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р’В Р Р†Р вЂљР’В Р В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р РЋРІвЂћСћР В Р’В Р В РІР‚В Р В Р вЂ Р В РІР‚С™Р РЋРІР‚С”Р В Р Р‹Р РЋРІР‚С”Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р В РІР‚В Р В Р’В Р Р†Р вЂљРЎв„ўР В Р вЂ Р Р†Р вЂљРЎвЂєР РЋРЎвЂєР В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р Р†РІР‚С›РЎС›Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р Р†РІР‚С›РЎС›Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р’В Р Р†Р вЂљР’В Р В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р РЋРІвЂћСћР В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р Р†РІР‚С›РЎС›Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р В РІР‚В Р В Р’В Р Р†Р вЂљРЎв„ўР В Р Р‹Р Р†РІР‚С›РЎС›Р В Р’В Р вЂ™Р’В Р В Р’В Р В РІР‚в„–Р В Р’В Р В РІР‚В Р В Р вЂ Р В РІР‚С™Р РЋРІР‚С”Р В Р Р‹Р РЋРІР‚С”Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р Р†РІР‚С›РІР‚вЂњР В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р’В Р Р†Р вЂљР’В Р В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р РЋРІвЂћСћР В Р’В Р В Р вЂ№Р В Р вЂ Р В РІР‚С™Р РЋРІР‚СњР В Р’В Р вЂ™Р’В Р В Р’В Р В РІР‚в„–Р В Р’В Р В Р вЂ№Р В Р вЂ Р В РІР‚С™Р РЋРІР‚СњР В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р Р†РІР‚С›РЎС›Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р В РІР‚В Р В Р’В Р Р†Р вЂљРЎв„ўР В Р вЂ Р Р†Р вЂљРЎвЂєР РЋРЎвЂєР В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р Р†РІР‚С›РЎС›Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р Р†РІР‚С›РЎС›Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р В РІР‚В Р В Р’В Р Р†Р вЂљРЎв„ўР В Р Р‹Р Р†РІР‚С›РЎС›Р В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р Р†РІР‚С›РЎС›Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р Р†РІР‚С›РЎС›Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р В РІР‚В Р В Р’В Р Р†Р вЂљРЎв„ўР В Р вЂ Р Р†Р вЂљРЎвЂєР РЋРЎвЂєР В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р Р†РІР‚С›РЎС›Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р В РІР‚В Р В Р’В Р Р†Р вЂљРЎв„ўР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р’В Р Р†Р вЂљР’В Р В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р РЋРІвЂћСћР В Р’В Р В Р вЂ№Р В Р вЂ Р Р†Р вЂљРЎвЂєР РЋРЎвЂєР В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р’В Р Р†Р вЂљРІвЂћвЂ“Р В Р’В Р вЂ™Р’В Р В Р’В Р Р†Р вЂљР’В Р В Р’В Р В РІР‚В Р В Р’В Р Р†Р вЂљРЎв„ўР В Р Р‹Р Р†Р вЂљРЎвЂќР В Р’В Р В Р вЂ№Р В Р Р‹Р Р†Р вЂљРЎвЂќР В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р Р†РІР‚С›РЎС›Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р В РІР‚В Р В Р’В Р Р†Р вЂљРЎв„ўР В Р вЂ Р Р†Р вЂљРЎвЂєР Р†Р вЂљРІР‚СљР В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р Р†Р вЂљРІвЂћСћР В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р вЂ Р В РІР‚С™Р Р†РІР‚С›РІР‚вЂњР В Р’В Р вЂ™Р’В Р В РІР‚в„ўР вЂ™Р’В Р В Р’В Р вЂ™Р’В Р В Р’В Р Р†Р вЂљРІвЂћвЂ“Р В Р’В Р вЂ™Р’В Р В Р’В Р Р†Р вЂљР’В Р В Р’В Р В РІР‚В Р В Р’В Р Р†Р вЂљРЎв„ўР В Р Р‹Р Р†Р вЂљРЎвЂќР В Р’В Р В Р вЂ№Р В Р Р‹Р Р†Р вЂљРЎвЂќ Drop-in Windows CUDA Driver API (nvcuda.dll) backed directly by GCL6 KMDF (gcl_kmdf.sys).
 * Enables unmodified CUDA Driver API & statically-linked cudart applications to run on bare-metal GCL6
 * without recompilation.
 */
#include <windows.h>
#include <stdarg.h>
#include <stddef.h>
#include <intrin.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "gcl6_uapi.h"
#include "gcl_wddm_transport.h"
#include "zstd.h"

#define DLLEXPORT __declspec(dllexport)

typedef int CUresult;
typedef int CUdevice;
typedef uint64_t CUdeviceptr;
typedef void *CUcontext;
typedef void *CUmodule;
typedef void *CUfunction;
typedef void *CUstream;
typedef void *CUevent;

#define CUDA_SUCCESS 0
#define CUDA_ERROR_INVALID_VALUE 1
#define CUDA_ERROR_OUT_OF_MEMORY 2
#define CUDA_ERROR_NOT_INITIALIZED 3
#define CUDA_ERROR_NO_DEVICE 100
#define CUDA_ERROR_INVALID_DEVICE 101
#define CUDA_ERROR_INVALID_IMAGE 200
#define CUDA_ERROR_FILE_NOT_FOUND 301
#define CUDA_ERROR_INVALID_CONTEXT 201
#define CUDA_ERROR_INVALID_HANDLE 400
#define CUDA_ERROR_NOT_FOUND 500
#define CUDA_ERROR_NOT_READY 600
#define CUDA_ERROR_NOT_SUPPORTED 801
#define CUDA_ERROR_UNKNOWN 999
#define GCL_CUDA_DRIVER_VERSION 13050

/* Lazy-once atomic cache for hot-path environment flags (avoids CRT getenv() on launch/flush/sync). */
#define GCL_ENV_INIT_BIT         (1L << 30)
#define GCL_ENV_NO_UM_GPFIFO     (1L << 0)
#define GCL_ENV_HIST_BATCH       (1L << 1)
#define GCL_ENV_W32_PROF         (1L << 2)
#define GCL_ENV_INK_WATCH        (1L << 3)
#define GCL_ENV_NO_PEER_BAR1     (1L << 4)
#define GCL_ENV_NO_PEER_CE2_PUSH (1L << 5)
#define GCL_ENV_NO_D2D_Q         (1L << 6)
#define GCL_ENV_PROF             (1L << 7)
#define GCL_ENV_PROF_VERBOSE     (1L << 8)
#define GCL_ENV_NO_VRAM_CACHE    (1L << 9)

static volatile LONG g_env_flags_bits = 0;

static __declspec(noinline) LONG gcl_env_flags_init_slow(void) {
    LONG bits = GCL_ENV_INIT_BIT;
    if (getenv("GCL6_NO_UM_GPFIFO"))     bits |= GCL_ENV_NO_UM_GPFIFO;
    if (getenv("GCL6_HIST_BATCH"))       bits |= GCL_ENV_HIST_BATCH;
    if (getenv("GCL6_W32_PROF"))         bits |= GCL_ENV_W32_PROF;
    if (getenv("GCL6_INK_WATCH"))        bits |= GCL_ENV_INK_WATCH;
    if (getenv("GCL6_NO_PEER_BAR1"))     bits |= GCL_ENV_NO_PEER_BAR1;
    if (getenv("GCL6_NO_PEER_CE2_PUSH")) bits |= GCL_ENV_NO_PEER_CE2_PUSH;
    if (getenv("GCL6_NO_D2D_Q"))         bits |= GCL_ENV_NO_D2D_Q;
    {
        const char *pf = getenv("GCL6_PROF");
        if (pf && pf[0] && pf[0] != '0') {
            bits |= GCL_ENV_PROF;
            if (atoi(pf) >= 2) bits |= GCL_ENV_PROF_VERBOSE;
        }
    }
    {
        const char *vc = getenv("GCL6_VRAM_CACHE");
        if (vc && vc[0] == '0') bits |= GCL_ENV_NO_VRAM_CACHE;
    }
    InterlockedExchange(&g_env_flags_bits, bits);
    return bits;
}

static inline LONG gcl_env_flags(void) {
    LONG v = g_env_flags_bits;
    if (v & GCL_ENV_INIT_BIT) return v;
    return gcl_env_flags_init_slow();
}

/* Built-in zero-overhead telemetry profiler (gated by cached GCL_ENV_PROF bit). */
typedef struct {
    uint64_t kernel_launches;
    uint64_t graph_launches;
    uint64_t p2p_um_gr_copies;
    uint64_t p2p_kmd_copies;
    uint64_t d2h_um_copies;
    uint64_t d2h_kmd_copies;
    uint64_t h2d_um_copies;
    uint64_t h2d_kmd_copies;
    uint64_t kmd_ioctls;
    uint64_t ptx_jit_compiles;
    uint64_t ptx_jit_cache_hits;
    uint64_t sync_waits;
} gcl_rs_prof_snapshot;

enum {
    GCL_PROF_KERNEL_LAUNCHES    = 0,
    GCL_PROF_GRAPH_LAUNCHES     = 1,
    GCL_PROF_P2P_UM_GR_COPIES   = 2,
    GCL_PROF_P2P_KMD_COPIES     = 3,
    GCL_PROF_D2H_UM_COPIES      = 4,
    GCL_PROF_D2H_KMD_COPIES     = 5,
    GCL_PROF_H2D_UM_COPIES      = 6,
    GCL_PROF_H2D_KMD_COPIES     = 7,
    GCL_PROF_KMD_IOCTLS         = 8,
    GCL_PROF_PTX_JIT_COMPILES   = 9,
    GCL_PROF_PTX_JIT_CACHE_HITS = 10,
    GCL_PROF_SYNC_WAITS         = 11
};

extern void gcl_cuda_rs_prof_inc(uint32_t metric_id, uint64_t delta);
extern int32_t gcl_cuda_rs_prof_snapshot(gcl_rs_prof_snapshot *out);
extern void gcl_cuda_rs_prof_reset(void);
extern void gcl_cuda_rs_prof_inc_ioctl_op(uint32_t op);
extern size_t gcl_cuda_rs_prof_snapshot_ioctl_ops(uint64_t *out, size_t cap);

static inline void gcl_prof_inc(uint32_t metric_id) {
    if (gcl_env_flags() & GCL_ENV_PROF) gcl_cuda_rs_prof_inc(metric_id, 1ULL);
}

#pragma pack(push, 1)
typedef struct {
    uint8_t  e_ident[16];
    uint16_t e_type, e_machine;
    uint32_t e_version;
    uint64_t e_entry, e_phoff, e_shoff;
    uint32_t e_flags;
    uint16_t e_ehsize, e_phentsize, e_phnum, e_shentsize, e_shnum, e_shstrndx;
} Elf64_Ehdr;
typedef struct {
    uint32_t sh_name, sh_type;
    uint64_t sh_flags, sh_addr, sh_offset, sh_size;
    uint32_t sh_link, sh_info;
    uint64_t sh_addralign, sh_entsize;
} Elf64_Shdr;
#pragma pack(pop)

#ifndef GCL_VA_PARTITIONS
#define GCL_VA_PARTITIONS 2U
#endif
#define GCL_MAX_DEVS 64
#define GCL_MAX_BUFS 16384
#define GCL_MAX_BATCH 64

typedef struct {
    uint64_t ring_epoch;
    uint32_t slot_cursor;
    uint32_t push_cursor;
    uint32_t last_bt0;
    uint32_t last_bt1;
    uint32_t ext_cb_cursor;
    uint32_t pad;
    uint32_t slot_tag[1024];
    uint32_t push_tag[256];
    uint32_t ext_cb_tag[64];
} gcl_rs_um_ring_state;
typedef char gcl_rs_um_ring_state_size_check[(sizeof(gcl_rs_um_ring_state) == 5408) ? 1 : -1];

typedef struct {
    HANDLE h;
    uint64_t hw_ready;
    uint64_t vram_bytes;
    uint64_t bar1_pa;
    uint64_t bar1_len;
    uint64_t bar1_mapped_base;
    uint64_t bar1_mapped_bytes;
    int bar1_win_queried;
    uint64_t bdf;
    uint32_t boot0;
    uint32_t pci_id;
    int cc_major;
    int cc_minor;
    int sm_count;
    int l2_bytes;
    int bus_width;
    int clk_khz;
    int mclk_khz;
    int max_threads_per_sm;
    int max_smem_per_sm;
    int max_smem_optin;
    int max_blocks_per_sm;
    char dev_name[96];
    int ctx_marker;
    uintptr_t d2h_first, d2h_end; /* conservative union of pending pinned writes */
    uint32_t nbatch;
    GCL6_LAUNCH_EX batch[GCL_MAX_BATCH];
    uint64_t batch_code_va[GCL_MAX_BATCH];
    uint32_t batch_code_bytes[GCL_MAX_BATCH];
    uint64_t batch_cb2_va[GCL_MAX_BATCH];
    uint32_t batch_cb2_sz[GCL_MAX_BATCH];
    uint64_t batch_cb3_va[GCL_MAX_BATCH];
    uint32_t batch_cb3_sz[GCL_MAX_BATCH];
    uint64_t batch_cb4_va[GCL_MAX_BATCH];
    uint32_t batch_cb4_sz[GCL_MAX_BATCH];
    uint64_t batch_ext_cb_va[GCL_MAX_BATCH];
    uint32_t batch_ext_cb_sz[GCL_MAX_BATCH];
    uint8_t *ext_cb_cpu;
    uint64_t ext_cb_va;
    int32_t  batch_ext_cb_slot[GCL_MAX_BATCH];
    CUstream batch_stream[GCL_MAX_BATCH];
    uint64_t peer_bar1_va[GCL_MAX_DEVS];
    uint32_t peer_bar1_bid[GCL_MAX_DEVS];
    uint64_t peer_enabled_mask;
    volatile LONG peer_imported_count;
    int peer_prefer_bar1;
    uint64_t vram_alloc_bytes;
    GCL6_UM_DOORBELL um;
    int um_ready;
    uint64_t um_epoch;
    uint32_t um_last_pid;
    uint32_t um_gr_ring_next;
    uint32_t um_gr_ring_tag[256];
    uint64_t um_gr_ring_epoch;
    gcl_rs_um_ring_state um_ring;
    uint8_t *um_ext_cpu;
    uint64_t um_ext_va;
    int um_ext_tried;
    uint32_t peer_ev_seq;
    int um_dirty;
    int hw_pending;
    uint32_t pending_tag;
    int cache_cfg;
    int shmem_cfg;
    int limits_init;
    size_t limits[16];
    int sticky_err;
    uint8_t stream_attr_apw[32];
    int stream_sync_policy;
    CRITICAL_SECTION dev_cs;
    int dev_cs_init;
    CRITICAL_SECTION um_cs;
    int um_cs_init;
    uint64_t last_gr_stream;
    int gr_multi_stream;
    uint32_t nb_graph_tag;
    uint64_t nb_graph_epoch, nb_graph_stream;
    uint64_t ce_upload_stream;
    uint32_t ce_upload_tag;
    int gr_all_nonblocking;
    uint32_t h2d_ring_ce2_tag[2];
    uint32_t h2d_ring_gr_tag[2];
    uint8_t *graph_read_host;
    uint64_t graph_read_va;
    uint64_t cond_stub_va;
    int cond_stub_tried;
    uint8_t *cond_slab_host;
    uint64_t cond_slab_va;
    uint32_t cond_slab_used;
    uint32_t *cond_def;
    uint8_t *cond_assign;
    uint8_t *h2d_ring_host;
    uint64_t h2d_ring_va;
    uint32_t h2d_ring_bank;
    uint32_t h2d_ring_off;
    int h2d_ring_tried;
    uint8_t *d2h_stg_host;
    uint64_t d2h_stg_va;
    int d2h_stg_tried;
    uint8_t *stg2d_host;
    uint64_t stg2d_va;
    size_t   stg2d_cap;
    int      stg2d_pinned;
    uint32_t w32_cnt;
    uint64_t w32_va[128];
    uint32_t w32_val[128];
    uint32_t d2d_q_cnt;
    uint32_t d2d_q_bid;
    struct { uint64_t src_va, dst_va; uint32_t len, pad; } d2d_q[512];
    CUfunction last_kern_fn;
    uint32_t last_seg_count;
    uint32_t last_seg_handle;
    CUfunction last_seg_fn0;
    CUfunction last_seg_fn1;
    uint32_t last_seg_pid0;
    uint32_t last_seg_pid1;
    int      is_wddm;
    int      ce2_ready;
    uint32_t wddm_adapter;
    uint64_t wddm_luid;
} gcl_drv_dev;

typedef struct {
    uint32_t id;
    uint64_t va;
    size_t len;
    int dev;
    int used;
    int is_vmm;
    int is_managed;
    int is_ipc;
    int advice_pref_loc;
    int advice_read_mostly;
    uint64_t vram_pa;
    void *pool;
    uint64_t peer_mapped_mask;
} gcl_drv_buf;

typedef struct {
    uint64_t hash;
    uint32_t idx; /* 1-based section index; 0 = empty */
} gcl_sh_ent;

typedef struct { uint16_t ord, off, sz; } gcl_kparam;

typedef struct {
    uint64_t handle;
    uint64_t stream_id;
    uint64_t last_tag_epoch;
    uint64_t wait_host_pending;
    uint32_t flags;
    int32_t priority;
    int32_t dev;
    uint32_t last_gr_tag;
    uint32_t slot_idx;
    uint32_t hp_pool_idx;
    uint32_t wr_pool_idx;
    int32_t sync_policy;
    uint32_t capture_state;
    uint32_t _pad;
    uint64_t capture_id;
} gcl_rs_stream_info;
typedef char gcl_rs_stream_info_size_check[(sizeof(gcl_rs_stream_info) == 80) ? 1 : -1];

typedef struct {
    uint64_t handle;
    uint64_t cubin_ptr;
    size_t cubin_len;
    uint64_t comp_buf_ptr;
    size_t comp_len;
    size_t comp_sz;
    size_t uncomp_len;
    uint64_t sh_ht_ptr;
    uint64_t fn_ht_ptr;
    uint64_t text_bloom[2];
    uint64_t single_text_name_ptr;
    uint64_t sym_bloom[2];
    int32_t owns_mem;
    int32_t comp_is_zstd;
    uint32_t sh_cap;
    int32_t sh_built;
    uint32_t fn_cap;
    uint32_t fn_cnt;
    uint32_t text_cnt;
    uint32_t sym_checked;
    uint32_t has_syms;
    uint32_t _pad;
} gcl_rs_mod_info;
typedef char gcl_rs_mod_info_size_check[(sizeof(gcl_rs_mod_info) == 152) ? 1 : -1];

typedef struct {
    uint64_t cb3_ptr;
    size_t cb3_sz;
    uint64_t cb3_va;
    uint64_t cb4_ptr;
    size_t cb4_sz;
    uint64_t cb4_va;
    int32_t cb3_checked;
    int32_t cb4_checked;
} gcl_rs_mod_dev_const;
typedef char gcl_rs_mod_dev_const_size_check[(sizeof(gcl_rs_mod_dev_const) == 56) ? 1 : -1];

typedef struct {
    uint64_t retiring_id;
    uint64_t cubin_ptr;
    uint64_t comp_buf_ptr;
    uint64_t sh_ht_ptr;
    uint64_t fn_ht_ptr;
    int32_t owns_mem;
    int32_t _pad;
    uint64_t cb3_va[GCL_MAX_DEVS];
    uint64_t cb4_va[GCL_MAX_DEVS];
    uint64_t cb4_cpu[GCL_MAX_DEVS];
} gcl_rs_mod_free_plan;
typedef char gcl_rs_mod_free_plan_size_check[(sizeof(gcl_rs_mod_free_plan) == 48 + GCL_MAX_DEVS * 24) ? 1 : -1];

typedef struct {
    int32_t dev;
    uint32_t prog_id;
    uint64_t text_owned_ptr;
} gcl_rs_mod_unload_item;
typedef char gcl_rs_mod_unload_item_size_check[(sizeof(gcl_rs_mod_unload_item) == 16) ? 1 : -1];

typedef struct {
    uint64_t mod_handle;
    uint64_t text_ptr;
    size_t text_sz;
    uint64_t c2_ptr;
    size_t c2_sz;
    int32_t dev;
    int32_t text_owned;
    uint32_t regs;
    uint32_t shmem;
    uint32_t lmem;
    uint32_t param_bytes;
    uint32_t param_cbank_off;
    uint32_t barriers;
    uint32_t nparams;
    uint32_t _pad;
} gcl_rs_func_spec;
typedef char gcl_rs_func_spec_size_check[(sizeof(gcl_rs_func_spec) == 80) ? 1 : -1];

typedef struct {
    uint64_t handle;
    uint64_t mod_handle;
    uint64_t text_ptr;
    size_t text_sz;
    uint64_t c2_ptr;
    size_t c2_sz;
    uint64_t code_va;
    uint64_t cb2_va;
    uint32_t prog_id;
    int32_t dev;
    uint32_t regs;
    uint32_t shmem;
    uint32_t lmem;
    uint32_t param_bytes;
    uint32_t param_cbank_off;
    uint32_t barriers;
    uint32_t max_dyn_smem;
    int32_t smem_carveout;
    int32_t cache_cfg;
    int32_t shmem_cfg;
    uint32_t nparams;
    uint32_t slot_idx;
} gcl_rs_func_info;
typedef char gcl_rs_func_info_size_check[(sizeof(gcl_rs_func_info) == 120) ? 1 : -1];

typedef struct {
    gcl_rs_func_info info;
    gcl_rs_mod_dev_const dev_const;
    uint64_t code_va_dev;
    uint64_t cb2_va_dev;
    uint64_t name_ptr;
    uint32_t prog_id_dev;
    int32_t has_mod_cubin;
    int32_t needs_cb34;
    int32_t resolved_dev;
} gcl_rs_func_launch_prep;
typedef char gcl_rs_func_launch_prep_size_check[(sizeof(gcl_rs_func_launch_prep) == 216) ? 1 : -1];

typedef struct {
    uint32_t loc_type;
    int32_t dev_id;
    uint32_t flags;
} gcl_rs_vmm_access_desc;
typedef char gcl_rs_vmm_access_desc_size_check[(sizeof(gcl_rs_vmm_access_desc) == 12) ? 1 : -1];

typedef struct {
    int32_t dev;
    int32_t _pad;
    uint64_t va;
    uint64_t size;
    uint64_t peer_mapped_mask;
} gcl_rs_vmm_reserve_free_info;
typedef char gcl_rs_vmm_reserve_free_info_size_check[(sizeof(gcl_rs_vmm_reserve_free_info) == 32) ? 1 : -1];

typedef struct {
    int32_t should_free;
    int32_t dev;
    uint64_t drv_handle;
} gcl_rs_vmm_phys_release_out;
typedef char gcl_rs_vmm_phys_release_out_size_check[(sizeof(gcl_rs_vmm_phys_release_out) == 16) ? 1 : -1];

typedef struct {
    uint32_t map_slot;
    int32_t dev;
    uint64_t va;
    uint64_t size;
    uint64_t phys_pa_off;
    uint32_t target_access;
    int32_t needs_ioctl;
} gcl_rs_vmm_update_step;
typedef char gcl_rs_vmm_update_step_size_check[(sizeof(gcl_rs_vmm_update_step) == 40) ? 1 : -1];

typedef struct {
    uint32_t alloc_type;
    uint32_t handle_types;
    uint32_t loc_type;
    uint32_t dev;
} gcl_rs_vmm_alloc_props_out;
typedef char gcl_rs_vmm_alloc_props_out_size_check[(sizeof(gcl_rs_vmm_alloc_props_out) == 16) ? 1 : -1];

extern int32_t gcl_cuda_rs_stream_create(int32_t dev, uint32_t flags, int32_t priority, gcl_rs_stream_info *out_info);
extern int32_t gcl_cuda_rs_stream_is_valid(uint64_t h);
extern int32_t gcl_cuda_rs_stream_is_nonblocking(uint64_t h);
extern int32_t gcl_cuda_rs_stream_get_info(uint64_t h, gcl_rs_stream_info *out_info);
extern int32_t gcl_cuda_rs_stream_dev_or_default(uint64_t h, int32_t cur_dev);
extern int32_t gcl_cuda_rs_stream_batch_mem_target(uint64_t h, int32_t cur_dev, int32_t *out_dev);
extern uint64_t gcl_cuda_rs_stream_next_id(void);
extern int32_t gcl_cuda_rs_stream_slot_matches_dev(uint32_t slot_idx, int32_t dev, uint64_t expected_id);
extern int32_t gcl_cuda_rs_stream_begin_destroy(uint64_t h, gcl_rs_stream_info *out_info);
extern int32_t gcl_cuda_rs_stream_finish_destroy(uint64_t h);
extern int32_t gcl_cuda_rs_stream_mark_gr(uint64_t h, uint64_t epoch, uint32_t tag);
extern int32_t gcl_cuda_rs_stream_set_wait_pending(uint64_t h, uint64_t ptr);
extern int32_t gcl_cuda_rs_stream_get_attr(uint64_t h, int32_t attr, uint8_t *out_buf, size_t out_cap);
extern int32_t gcl_cuda_rs_stream_set_attr(uint64_t h, int32_t attr, const uint8_t *val, size_t val_len);
extern int32_t gcl_cuda_rs_stream_copy_attrs(uint64_t dst_h, uint64_t src_h);
extern int32_t gcl_cuda_rs_stream_begin_capture(uint64_t h, int32_t mode, uint64_t *out_cap_id);
extern int32_t gcl_cuda_rs_stream_end_capture(uint64_t h);
extern int32_t gcl_cuda_rs_stream_invalidate_capture(uint64_t h);
extern int32_t gcl_cuda_rs_stream_get_capture_info(uint64_t h, uint32_t *out_state, uint64_t *out_cap_id, size_t *out_num_deps);
extern int32_t gcl_cuda_rs_stream_update_capture_deps(uint64_t h, const uint64_t *deps, size_t ndeps, uint32_t flags);
extern int32_t gcl_cuda_rs_stream_get_capture_deps(uint64_t h, uint64_t *out_deps, size_t cap, size_t *out_count);

extern int32_t gcl_cuda_rs_mod_loading_mode(void);
extern int32_t gcl_cuda_rs_mod_create(uint64_t *out_mod);
extern int32_t gcl_cuda_rs_mod_is_valid(uint64_t hmod);
extern int32_t gcl_cuda_rs_mod_set_lazy(uint64_t hmod, uint64_t comp_buf, size_t comp_len, size_t comp_sz, size_t uncomp_len, int32_t comp_is_zstd);
extern int32_t gcl_cuda_rs_mod_set_cubin(uint64_t hmod, uint64_t cubin, size_t cubin_len, int32_t owns_mem);
extern int32_t gcl_cuda_rs_mod_clear_comp_buf(uint64_t hmod);
extern int32_t gcl_cuda_rs_mod_get_info(uint64_t hmod, gcl_rs_mod_info *out_info);
extern int32_t gcl_cuda_rs_mod_set_sh_ht(uint64_t hmod, uint64_t sh_ht, uint32_t sh_cap, const uint64_t *text_bloom2, uint32_t text_cnt, uint64_t single_text_name);
extern int32_t gcl_cuda_rs_mod_set_fn_ht(uint64_t hmod, uint64_t fn_ht, uint32_t fn_cap, uint32_t fn_cnt);
extern int32_t gcl_cuda_rs_mod_set_sym_bloom(uint64_t hmod, const uint64_t *sym_bloom2, uint32_t has_syms);
extern int32_t gcl_cuda_rs_mod_get_dev_const(uint64_t hmod, int32_t dev, gcl_rs_mod_dev_const *out_const);
extern int32_t gcl_cuda_rs_mod_set_dev_const(uint64_t hmod, int32_t dev, const gcl_rs_mod_dev_const *inp);
extern int32_t gcl_cuda_rs_mod_unload(uint64_t hmod, gcl_rs_mod_free_plan *out_plan);
extern size_t gcl_cuda_rs_mod_drain_unloads(uint64_t retiring_id, gcl_rs_mod_unload_item *out_items, size_t cap);
extern int32_t gcl_cuda_rs_mod_func_create(const gcl_rs_func_spec *spec, const uint8_t *name, size_t name_len, const gcl_kparam *kparams, gcl_rs_func_info *out_info);
extern int32_t gcl_cuda_rs_mod_func_find(uint64_t hmod, int32_t dev, const uint8_t *name, size_t name_len, uint64_t *out_func);
extern int32_t gcl_cuda_rs_mod_func_get_info(uint64_t hfunc, gcl_rs_func_info *out_info);
extern int32_t gcl_cuda_rs_mod_func_get_name(uint64_t hfunc, const uint8_t **out_name);
extern int32_t gcl_cuda_rs_mod_func_get_params(uint64_t hfunc, gcl_kparam *out_params, uint32_t cap, uint32_t *out_nparams);
extern int32_t gcl_cuda_rs_mod_func_get_loaded_dev(uint64_t hfunc, int32_t dev, uint32_t *out_prog_id, uint64_t *out_code_va, uint64_t *out_cb2_va);
extern int32_t gcl_cuda_rs_mod_func_set_loaded_dev(uint64_t hfunc, int32_t dev, uint32_t prog_id, uint64_t code_va, uint64_t cb2_va);
extern int32_t gcl_cuda_rs_mod_func_launch_prep(uint64_t hfunc, int32_t dev, gcl_rs_func_launch_prep *out_prep, gcl_kparam *out_params, uint32_t params_cap);
extern int32_t gcl_cuda_rs_mod_func_get_attr(uint64_t hfunc, int32_t attrib, int32_t *out_val);
extern int32_t gcl_cuda_rs_mod_func_set_attr(uint64_t hfunc, int32_t attrib, int32_t value, int32_t max_optin);
extern int32_t gcl_cuda_rs_mod_func_set_cache_cfg(uint64_t hfunc, int32_t config);
extern int32_t gcl_cuda_rs_mod_func_set_shmem_cfg(uint64_t hfunc, int32_t config);
extern const uint8_t *gcl_cuda_rs_mod_lookup_prog_name(int32_t dev, uint32_t pid);

extern int32_t gcl_cuda_rs_vmm_mgr_reserve_insert(int32_t dev, uint64_t va, uint64_t size, uint32_t drv_handle);
extern void gcl_cuda_rs_vmm_mgr_set_peer_bit(uint64_t va, int32_t peer_dev, int32_t enable);
extern void gcl_cuda_rs_vmm_mgr_clear_peer_dev(int32_t dev);
extern int32_t gcl_cuda_rs_vmm_mgr_begin_free_reserve(uint64_t ptr, uint64_t size, gcl_rs_vmm_reserve_free_info *out_info);
extern int32_t gcl_cuda_rs_vmm_mgr_unmap_next_in_range(int32_t dev, uint64_t ptr, uint64_t size, gcl_rs_vmm_phys_release_out *out_rel);
extern int32_t gcl_cuda_rs_vmm_mgr_has_phys_slot(void);
extern int32_t gcl_cuda_rs_vmm_mgr_create_phys(int32_t dev, uint64_t drv_handle, uint64_t phys_pa, uint64_t size, uint32_t alloc_type, uint32_t handle_types, uint64_t *out_handle);
extern int32_t gcl_cuda_rs_vmm_mgr_release_phys(uint64_t handle, gcl_rs_vmm_phys_release_out *out_rel);
extern int32_t gcl_cuda_rs_vmm_mgr_map(uint64_t ptr, uint64_t size, uint64_t offset, uint64_t handle, uint64_t flags);
extern int32_t gcl_cuda_rs_vmm_mgr_validate_unmap_range(uint64_t ptr, uint64_t size);
extern int32_t gcl_cuda_rs_vmm_mgr_validate_update(uint64_t ptr, uint64_t size, const gcl_rs_vmm_access_desc *descs, size_t count, int32_t ndevs, int32_t unmap, uint64_t *out_seen, uint64_t *out_rw);
extern int32_t gcl_cuda_rs_vmm_mgr_pop_peer_mask(uint64_t ptr, uint64_t size, gcl_rs_vmm_reserve_free_info *out_info);
extern int32_t gcl_cuda_rs_vmm_mgr_next_update_op(uint64_t ptr, uint64_t size, uint64_t seen, uint64_t rw, int32_t unmap, size_t *io_cursor, gcl_rs_vmm_update_step *out_step);
extern int32_t gcl_cuda_rs_vmm_mgr_commit_update_op(uint32_t map_slot, uint32_t target_access, int32_t unmap, gcl_rs_vmm_phys_release_out *out_rel);
extern int32_t gcl_cuda_rs_vmm_mgr_get_access(uint64_t ptr, uint32_t loc_type, int32_t loc_dev, int32_t ndevs, uint64_t *out_flags);
extern int32_t gcl_cuda_rs_vmm_mgr_retain_handle(uint64_t va, uint64_t *out_handle);
extern int32_t gcl_cuda_rs_vmm_mgr_get_alloc_props(uint64_t handle, gcl_rs_vmm_alloc_props_out *out_props);
typedef struct { uint64_t token, base_va, offset, len; uint32_t dev; int32_t resolved_dev; } gcl_rs_ipc_mem_fields;
typedef struct { uint32_t dev, flags; char name[48]; } gcl_rs_ipc_ev_fields;
extern int32_t gcl_cuda_rs_vmm_validate_create(uint64_t size, uint32_t loc_type, int32_t loc_id, int32_t ndevs, int32_t cur_dev, int32_t *out_dev);
extern int32_t gcl_cuda_rs_ipc_mem_encode(uint64_t token, uint64_t base_va, uint64_t offset, uint64_t len, uint32_t dev, uint8_t *out_handle64);
extern int32_t gcl_cuda_rs_ipc_mem_decode(const uint8_t *handle64, int32_t ndevs, int32_t cur_dev, gcl_rs_ipc_mem_fields *out_fields);
extern int32_t gcl_cuda_rs_ipc_mem_resolve_dptr(uint64_t imported_base_va, uint64_t imported_len, uint64_t offset, uint64_t *out_dptr);
extern int32_t gcl_cuda_rs_ipc_ev_encode(uint32_t dev, uint32_t flags, const uint8_t *name_ptr, size_t name_max, uint8_t *out_handle64);
extern int32_t gcl_cuda_rs_ipc_ev_decode(const uint8_t *handle64, gcl_rs_ipc_ev_fields *out_fields);

static inline const char *gcl_fn_name(CUfunction fn) {
    const uint8_t *nm = NULL;
    if (fn && gcl_cuda_rs_mod_func_get_name((uint64_t)(uintptr_t)fn, &nm) == CUDA_SUCCESS && nm) {
        return (const char *)nm;
    }
    return "?";
}

static inline const char *gcl_seg_node_name(CUfunction fn, uint32_t pid) {
    if (fn) return gcl_fn_name(fn);
    return pid == 0xFFFEU ? "copy2d" : (pid == 0xFFFFU ? "copy" : "?");
}

typedef struct {
    LARGE_INTEGER ts;
    int recorded;
    volatile LONG complete;
    uint32_t gr_tag, ce_tag;
    uint32_t peer_sem_seq;
    int peer_sem_valid;
    uint64_t generation;
    uint64_t um_epoch;
    uint64_t capture_id;
    int32_t cap_node_plus1;
    unsigned int flags;
    int dev;
    HANDLE ipc_ev;
    char ipc_name[48];
    uint64_t stream;
    volatile LONG *host_pending_ptr;
} gcl_drv_event;

static CRITICAL_SECTION g_cs;
static CRITICAL_SECTION g_um_cs;
static CRITICAL_SECTION g_uva_cs; /* Leaf lock for automatic UVA host-ptr translation table */
static int g_cs_init = 0;
static CRITICAL_SECTION *gcl_dev_um_cs(gcl_drv_dev *dc) {
    if (dc && dc->um_cs_init) return &dc->um_cs;
    return g_cs_init ? &g_um_cs : NULL;
}
static CRITICAL_SECTION *gcl_handle_um_cs(HANDLE h);
#define GCL_MOCK_WDDM_HANDLE ((HANDLE)(uintptr_t)0x77DD0001ULL)
typedef struct {
    int      used;
    uint64_t va;
    size_t   len;
    uint8_t *mem;
} gcl_mock_wddm_buf_t;
static gcl_mock_wddm_buf_t g_mock_wddm_bufs[512];
static gcl_mock_wddm_buf_t g_mock_wddm_uvas[256];
static uint64_t g_mock_wddm_next_va = 0x8000000000ULL;

static uint8_t *gcl_mock_wddm_resolve_va(uint64_t va, size_t len) {
    for (int i = 0; i < 512; i++) {
        if (!g_mock_wddm_bufs[i].used || !g_mock_wddm_bufs[i].mem) continue;
        uint64_t base = g_mock_wddm_bufs[i].va;
        size_t blen = g_mock_wddm_bufs[i].len;
        if (va >= base && va <= base + blen && len <= (base + blen) - va) {
            return g_mock_wddm_bufs[i].mem + (size_t)(va - base);
        }
    }
    for (int i = 0; i < 256; i++) {
        if (!g_mock_wddm_uvas[i].used || !g_mock_wddm_uvas[i].mem) continue;
        uint64_t base = g_mock_wddm_uvas[i].va;
        size_t blen = g_mock_wddm_uvas[i].len;
        if (va >= base && va <= base + blen && len <= (base + blen) - va) {
            return g_mock_wddm_uvas[i].mem + (size_t)(va - base);
        }
    }
    return NULL;
}

static BOOL gcl_mock_wddm_ioctl(DWORD code, void *in_b, DWORD in_sz, void *out_b, DWORD out_sz, DWORD *ret) {
    if (ret) *ret = 0;
    if (code == IOCTL_GCL6_REQ) {
        if (!in_b || in_sz < sizeof(GCL6_REQ_PKT)) return FALSE;
        const GCL6_REQ_PKT *pkt = (const GCL6_REQ_PKT *)in_b;
        if (!pkt->hdr_ptr || pkt->hdr_bytes < 64 || !pkt->rep_ptr || pkt->rep_bytes < 64) return FALSE;
        const uint64_t *hdr = (const uint64_t *)(uintptr_t)pkt->hdr_ptr;
        uint64_t *rep = (uint64_t *)(uintptr_t)pkt->rep_ptr;
        if (hdr[0] != GCL6_MAGIC) return FALSE;
        memset(rep, 0, 64);
        rep[0] = GCL6_MAGIC;
        rep[1] = hdr[1];
        switch (hdr[1]) {
        case GCL6_OP_INIT:
        case GCL6_OP_ALLOC_PINNED:
            /* Exact gcl_wddm_hw_bridge.c:415-417 behavior: rep[2] = 0ULL */
            rep[2] = 0ULL;
            if (ret) *ret = sizeof(GCL6_REQ_PKT);
            return TRUE;
        case GCL6_OP_ALLOC_VRAM: {
            size_t sz = (size_t)((hdr[2] + 4095ULL) & ~4095ULL);
            if (!sz) sz = 4096U;
            for (int i = 0; i < 512; i++) {
                if (!g_mock_wddm_bufs[i].used) {
                    uint8_t *m = (uint8_t *)VirtualAlloc(NULL, sz, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
                    if (!m) return FALSE;
                    uint64_t va = g_mock_wddm_next_va;
                    g_mock_wddm_next_va += ((uint64_t)sz + 65535ULL) & ~65535ULL;
                    g_mock_wddm_bufs[i].used = 1;
                    g_mock_wddm_bufs[i].va = va;
                    g_mock_wddm_bufs[i].len = sz;
                    g_mock_wddm_bufs[i].mem = m;
                    rep[2] = (uint64_t)(i + 1);
                    rep[3] = va;
                    rep[4] = va;
                    if (ret) *ret = sizeof(GCL6_REQ_PKT);
                    return TRUE;
                }
            }
            return FALSE;
        }
        case GCL6_OP_FREE: {
            uint64_t bid = hdr[2];
            if (bid >= 1ULL && bid <= 512ULL && g_mock_wddm_bufs[bid - 1].used) {
                if (g_mock_wddm_bufs[bid - 1].mem) VirtualFree(g_mock_wddm_bufs[bid - 1].mem, 0, MEM_RELEASE);
                memset(&g_mock_wddm_bufs[bid - 1], 0, sizeof(g_mock_wddm_bufs[0]));
            }
            rep[2] = 1ULL;
            if (ret) *ret = sizeof(GCL6_REQ_PKT);
            return TRUE;
        }
        case GCL6_OP_BUF_VA: {
            uint64_t bid = hdr[2];
            if (bid < 1ULL || bid > 512ULL || !g_mock_wddm_bufs[bid - 1].used) return FALSE;
            rep[2] = g_mock_wddm_bufs[bid - 1].va;
            if (ret) *ret = sizeof(GCL6_REQ_PKT);
            return TRUE;
        }
        case GCL6_OP_MEM_INFO:
            rep[2] = 24ULL << 30;
            rep[3] = 20ULL << 30;
            if (ret) *ret = sizeof(GCL6_REQ_PKT);
            return TRUE;
        case GCL6_OP_HW_STATUS:
            rep[2] = 1ULL | 4ULL; /* HwReady | Ce2Ready */
            if (ret) *ret = sizeof(GCL6_REQ_PKT);
            return TRUE;
        case GCL6_OP_SYNC:
        case GCL6_OP_HW_INFO:
        case GCL6_OP_TEX_SET:
            if (ret) *ret = sizeof(GCL6_REQ_PKT);
            return TRUE;
        case GCL6_OP_PIN_UVA: {
            uint64_t host_ptr = hdr[2];
            size_t len = (size_t)(hdr[3] & ~(1ULL << 63));
            if (!host_ptr || !len) return FALSE;
            for (int i = 0; i < 256; i++) {
                if (!g_mock_wddm_uvas[i].used) {
                    uint64_t page_off = host_ptr & 4095ULL;
                    uint64_t va_base = g_mock_wddm_next_va;
                    size_t aligned_len = (size_t)(((page_off + (uint64_t)len) + 4095ULL) & ~4095ULL);
                    g_mock_wddm_next_va += ((uint64_t)aligned_len + 65535ULL) & ~65535ULL;
                    g_mock_wddm_uvas[i].used = 1;
                    g_mock_wddm_uvas[i].va = va_base;
                    g_mock_wddm_uvas[i].len = aligned_len;
                    g_mock_wddm_uvas[i].mem = (uint8_t *)(uintptr_t)(host_ptr - page_off);
                    rep[2] = va_base + page_off;
                    if (ret) *ret = sizeof(GCL6_REQ_PKT);
                    return TRUE;
                }
            }
            return FALSE;
        }
        case GCL6_OP_UNPIN_UVA: {
            uint64_t gpu_va = hdr[2];
            for (int i = 0; i < 256; i++) {
                if (g_mock_wddm_uvas[i].used &&
                    gpu_va >= g_mock_wddm_uvas[i].va &&
                    gpu_va < g_mock_wddm_uvas[i].va + g_mock_wddm_uvas[i].len) {
                    memset(&g_mock_wddm_uvas[i], 0, sizeof(g_mock_wddm_uvas[0]));
                    break;
                }
            }
            rep[2] = 0ULL;
            if (ret) *ret = sizeof(GCL6_REQ_PKT);
            return TRUE;
        }
        default:
            SetLastError(ERROR_NOT_SUPPORTED);
            return FALSE;
        }
    } else if (code == IOCTL_GCL6_VRAM_XFER) {
        if (!in_b || in_sz < sizeof(GCL6_VRAM_XFER) || !out_b || out_sz < sizeof(GCL6_VRAM_XFER)) return FALSE;
        GCL6_VRAM_XFER *xf = (GCL6_VRAM_XFER *)out_b;
        if (xf != in_b) memcpy(xf, in_b, sizeof(*xf));
        if (xf->magic != GCL6_MAGIC) return FALSE;
        if (xf->is_write == GCL6_XFER_STAGE_H2D || xf->is_write == 1U) {
            if (xf->buf_id < 1U || xf->buf_id > 512U || !g_mock_wddm_bufs[xf->buf_id - 1U].used) return FALSE;
            gcl_mock_wddm_buf_t *mb = &g_mock_wddm_bufs[xf->buf_id - 1U];
            if (xf->offset > mb->len || xf->len > mb->len - (size_t)xf->offset) return FALSE;
            memcpy(mb->mem + (size_t)xf->offset, (const void *)(uintptr_t)xf->user_ptr, (size_t)xf->len);
            xf->rep = xf->len;
            if (ret) *ret = sizeof(*xf);
            return TRUE;
        } else if (xf->is_write == GCL6_XFER_STAGE_D2H || xf->is_write == 0U) {
            if (xf->buf_id < 1U || xf->buf_id > 512U || !g_mock_wddm_bufs[xf->buf_id - 1U].used) return FALSE;
            gcl_mock_wddm_buf_t *mb = &g_mock_wddm_bufs[xf->buf_id - 1U];
            if (xf->offset > mb->len || xf->len > mb->len - (size_t)xf->offset) return FALSE;
            memcpy((void *)(uintptr_t)xf->user_ptr, mb->mem + (size_t)xf->offset, (size_t)xf->len);
            xf->rep = xf->len;
            if (ret) *ret = sizeof(*xf);
            return TRUE;
        } else if (xf->is_write == 5U || xf->is_write == 8U) {
            if (xf->buf_id < 1U || xf->buf_id > 512U || !g_mock_wddm_bufs[xf->buf_id - 1U].used) return FALSE;
            gcl_mock_wddm_buf_t *mb = &g_mock_wddm_bufs[xf->buf_id - 1U];
            if (xf->offset > mb->len || xf->len > mb->len - (size_t)xf->offset) return FALSE;
            uint8_t *dp = gcl_mock_wddm_resolve_va(xf->user_ptr, (size_t)xf->len);
            if (!dp) return FALSE;
            memcpy(dp, mb->mem + (size_t)xf->offset, (size_t)xf->len);
            xf->rep = xf->len;
            if (xf->is_write == 8U) xf->offset = 1ULL;
            if (ret) *ret = sizeof(*xf);
            return TRUE;
        } else if (xf->is_write == 6U || xf->is_write == 7U) {
            if (xf->buf_id < 1U || xf->buf_id > 512U || !g_mock_wddm_bufs[xf->buf_id - 1U].used) return FALSE;
            gcl_mock_wddm_buf_t *mb = &g_mock_wddm_bufs[xf->buf_id - 1U];
            if (xf->offset > mb->len || xf->len > mb->len - (size_t)xf->offset) return FALSE;
            uint8_t *sp = gcl_mock_wddm_resolve_va(xf->user_ptr, (size_t)xf->len);
            if (!sp) return FALSE;
            memcpy(mb->mem + (size_t)xf->offset, sp, (size_t)xf->len);
            xf->rep = xf->len;
            if (xf->is_write == 7U) xf->offset = 1ULL;
            if (ret) *ret = sizeof(*xf);
            return TRUE;
        } else if (xf->is_write == 9U) {
            const struct { uint64_t src_va, dst_va; uint32_t len, pad; } *items =
                (const void *)(uintptr_t)xf->user_ptr;
            for (uint64_t k = 0; k < xf->len; k++) {
                uint8_t *sp = gcl_mock_wddm_resolve_va(items[k].src_va, items[k].len);
                uint8_t *dp = gcl_mock_wddm_resolve_va(items[k].dst_va, items[k].len);
                if (!sp || !dp) return FALSE;
                memmove(dp, sp, items[k].len);
            }
            xf->rep = xf->len;
            if (ret) *ret = sizeof(*xf);
            return TRUE;
        } else if (xf->is_write == 10U) {
            struct { uint64_t src_va, dst_va; uint32_t sp, dp, w, h; } d2d;
            if (xf->len < sizeof(d2d)) return FALSE;
            memcpy(&d2d, (const void *)(uintptr_t)xf->user_ptr, sizeof(d2d));
            for (uint32_t y = 0; y < d2d.h; y++) {
                uint8_t *sp = gcl_mock_wddm_resolve_va(d2d.src_va + (uint64_t)y * d2d.sp, d2d.w);
                uint8_t *dp = gcl_mock_wddm_resolve_va(d2d.dst_va + (uint64_t)y * d2d.dp, d2d.w);
                if (!sp || !dp) return FALSE;
                memmove(dp, sp, d2d.w);
            }
            xf->rep = sizeof(d2d);
            if (ret) *ret = sizeof(*xf);
            return TRUE;
        }
        return FALSE;
    } else if (code == IOCTL_GCL6_LAUNCH_EX || code == IOCTL_GCL6_LAUNCH_FAST) {
        if (!in_b || in_sz < sizeof(GCL6_LAUNCH_EX)) return FALSE;
        GCL6_LAUNCH_EX *ex = (GCL6_LAUNCH_EX *)(out_b ? out_b : in_b);
        if (ex->prog_id == 0xFFFFU && ex->param_bytes >= 20U) {
            uint64_t sVa = 0, dVa = 0; uint32_t n32 = 0;
            memcpy(&sVa, ex->params + 0, 8);
            memcpy(&dVa, ex->params + 8, 8);
            memcpy(&n32, ex->params + 16, 4);
            size_t nb = (size_t)n32 * 16ULL;
            uint8_t *sp = gcl_mock_wddm_resolve_va(sVa, nb);
            uint8_t *dp = gcl_mock_wddm_resolve_va(dVa, nb);
            if (sp && dp) memmove(dp, sp, nb);
        }
        ex->rep[0] = 0ULL;
        if (ret) *ret = sizeof(GCL6_LAUNCH_EX);
        return TRUE;
    } else if (code == IOCTL_GCL6_LAUNCH_BATCH) {
        if (!in_b || in_sz < sizeof(GCL6_LAUNCH_BATCH)) return FALSE;
        GCL6_LAUNCH_BATCH *lb = (GCL6_LAUNCH_BATCH *)(out_b ? out_b : in_b);
        const GCL6_LAUNCH_EX *items = (const GCL6_LAUNCH_EX *)(uintptr_t)lb->items_ptr;
        for (uint32_t k = 0; k < lb->count && items; k++) {
            if (items[k].prog_id == 0xFFFFU && items[k].param_bytes >= 20U) {
                uint64_t sVa = 0, dVa = 0; uint32_t n32 = 0;
                memcpy(&sVa, items[k].params + 0, 8);
                memcpy(&dVa, items[k].params + 8, 8);
                memcpy(&n32, items[k].params + 16, 4);
                size_t nb = (size_t)n32 * 16ULL;
                uint8_t *sp = gcl_mock_wddm_resolve_va(sVa, nb);
                uint8_t *dp = gcl_mock_wddm_resolve_va(dVa, nb);
                if (sp && dp) memmove(dp, sp, nb);
            }
        }
        lb->rep[0] = 0ULL;
        if (ret) *ret = sizeof(GCL6_LAUNCH_BATCH);
        return TRUE;
    }
    SetLastError(ERROR_NOT_SUPPORTED);
    return FALSE;
}

static BOOL gcl_ioctl(HANDLE h, DWORD code, void *in_b, DWORD in_sz, void *out_b, DWORD out_sz, DWORD *ret, LPOVERLAPPED ov) {
    LONG ef = gcl_env_flags();
    if (ef & GCL_ENV_PROF) {
        gcl_cuda_rs_prof_inc(GCL_PROF_KMD_IOCTLS, 1ULL);
        if (ef & GCL_ENV_PROF_VERBOSE) {
            uint32_t op = 0U;
            if (code == IOCTL_GCL6_REQ) {
                if (in_b && in_sz >= sizeof(GCL6_REQ_PKT)) {
                    const GCL6_REQ_PKT *pkt = (const GCL6_REQ_PKT *)in_b;
                    if (pkt->hdr_ptr && pkt->hdr_bytes >= 16U) {
                        const uint64_t *hdr = (const uint64_t *)(uintptr_t)pkt->hdr_ptr;
                        uint64_t raw = hdr[1];
                        op = (raw < 60ULL) ? (uint32_t)raw : 0U;
                    }
                }
            } else if (code == IOCTL_GCL6_VRAM_XFER) {
                op = 60U;
            } else if (code == IOCTL_GCL6_LAUNCH_BATCH) {
                op = 61U;
            } else if (code == IOCTL_GCL6_LAUNCH_FAST) {
                op = 62U;
            } else if (code == IOCTL_GCL6_MAP_DOORBELL) {
                op = 63U;
            }
            gcl_cuda_rs_prof_inc_ioctl_op(op);
        }
    }
    CRITICAL_SECTION *ucs = gcl_handle_um_cs(h);
    if (ucs) EnterCriticalSection(ucs);
    BOOL ok;
    if (h == GCL_MOCK_WDDM_HANDLE) {
        ok = gcl_mock_wddm_ioctl(code, in_b, in_sz, out_b, out_sz, ret);
    } else if (gcl_wddm_is_synth_handle(h)) {
        ok = gcl_wddm_transport_ioctl(gcl_wddm_handle_to_adapter(h), code, in_b, in_sz, out_b, out_sz, ret);
    } else {
        ok = DeviceIoControl(h, code, in_b, in_sz, out_b, out_sz, ret, ov);
    }
    if (ucs) LeaveCriticalSection(ucs);
    return ok;
}
static int g_inited = 0;
static int g_nvcuda_log = -1;
static void ensure_um_doorbell(int dev);
static inline int gcl_stream_is_nb_raw(CUstream h) {
    return gcl_cuda_rs_stream_is_nonblocking((uint64_t)(uintptr_t)h);
}
static void gcl_stream_mark_gr(CUstream h, uint64_t epoch, uint32_t tag);
static int gcl_stream_gr_done(gcl_drv_dev *dc, CUstream h);
/* Under dev_cs, prove only the last nonblocking graph is outstanding on
 * GR. Earlier work from the upload stream must be complete before CE2
 * can proceed. Never retire the graph's fence when only CE2 completes. */
static int gcl_independent_graph(gcl_drv_dev *dc, CUstream stream) {
    if (!dc->hw_pending || dc->nbatch || dc->d2d_q_cnt || dc->w32_cnt ||
        !dc->um_ready || !dc->um.sem_va || dc->um_epoch != dc->nb_graph_epoch ||
        !dc->nb_graph_tag || dc->pending_tag != dc->nb_graph_tag ||
        dc->nb_graph_stream == (uint64_t)(uintptr_t)stream ||
        !gcl_stream_is_nb_raw(stream)) return 0;
    volatile uint32_t *sem=(volatile uint32_t *)(uintptr_t)dc->um.sem_va;
    return (sem[0x100/4+19]&1U) && (int32_t)(*sem-(dc->nb_graph_tag-1U))>=0;
}
static LONGLONG g_um_spin_250us_ticks = 0;
static inline LONGLONG gcl_um_spin_budget_ticks(void) {
    LONGLONG budget = g_um_spin_250us_ticks;
    if (!budget) {
        LARGE_INTEGER qf;
        QueryPerformanceFrequency(&qf);
        budget = (qf.QuadPart >= 4000LL) ? (qf.QuadPart / 4000LL) : 1LL;
        g_um_spin_250us_ticks = budget;
    }
    return budget;
}
/* Adaptive 250 us _mm_pause() spin before yielding with Sleep(0).
 * Returns 1 if *sem reached target within max_ms, 0 on timeout. */
static inline int gcl_um_spin_wait_sem(volatile uint32_t *sem, uint32_t target, ULONGLONG max_ms) {
    if ((int32_t)(*sem - target) >= 0) return 1;
    uint32_t spins = 0U;
    LONGLONG q_start = 0;
    int past_spin_budget = 0;
    ULONGLONG t0 = 0ULL;
    while ((int32_t)(*sem - target) < 0) {
        _mm_pause();
        if ((++spins & 1023U) == 0U) {
            if (!past_spin_budget) {
                LONGLONG budget = gcl_um_spin_budget_ticks();
                LARGE_INTEGER qn;
                QueryPerformanceCounter(&qn);
                if (!q_start) {
                    q_start = qn.QuadPart;
                } else if (qn.QuadPart - q_start >= budget || spins >= 65536U) {
                    past_spin_budget = 1;
                }
            }
            if (past_spin_budget && (spins & 4095U) == 0U) {
                ULONGLONG now = GetTickCount64();
                if (!t0) t0 = now;
                else if (now - t0 >= max_ms) return 0;
                Sleep(0);
            }
        }
    }
    return 1;
}
static inline CUresult gcl_wait_ce2_tag(gcl_drv_dev *dc, uint32_t tag) {
    if (!tag || !dc->um_ready) return CUDA_SUCCESS;
    volatile uint32_t *ce2_sem = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x380);
    return gcl_um_spin_wait_sem(ce2_sem, tag, 3000ULL) ? CUDA_SUCCESS : (CUresult)719;
}
static volatile LONG g_any_batch = 0;
static uint64_t g_wf_flag = 0ULL;
static uint32_t g_wf_want = 0U;
static int g_watch_wf = -1;
static inline int wf_on(void) {
    if (g_watch_wf < 0) { const char *v = getenv("GCL6_WATCH_WF"); g_watch_wf = (v && v[0] && v[0] != '0') ? 1 : 0; }
    return g_watch_wf;
}
static void *find_uva_host_ptr(CUdeviceptr dptr);
static LARGE_INTEGER g_qpc_freq = { 0 };

/* ===== W32 Default Toggle & Opt-in Microsecond QPC Profiler ===== */
extern int32_t gcl_cuda_rs_qmd_apply_prefetch(uint32_t *qmd, size_t qmd_words, uint64_t code_va, uint32_t code_bytes);
extern uint32_t gcl_cuda_rs_qmd_smem_cfg_for_bytes(uint32_t bytes);
extern uint32_t gcl_cuda_rs_qmd_sass_version_for_boot0(uint32_t boot0);
extern uint32_t gcl_cuda_rs_qmd_calc_smem_target_cfg(uint32_t boot0, uint32_t smem_aligned, uint32_t regs, uint32_t bx, uint32_t by, uint32_t bz, uint32_t carve_hint);
extern uint32_t gcl_cuda_rs_qmd_pack_launch_regs(uint32_t regs, uint32_t barriers, int32_t smem_carveout, uint32_t max_smem, uint32_t smem_bytes);
extern int32_t gcl_cuda_rs_lz4_decompress(const uint8_t *src, size_t src_len, uint8_t *dst, size_t dst_len);
extern uint64_t gcl_cuda_rs_fatbin_fnv1a64_cstr(const uint8_t *data, size_t max_len);
extern uint64_t gcl_cuda_rs_fatbin_fnv1a64(const uint8_t *data, size_t len, uint64_t seed);
typedef struct { uint64_t fat_size; uint32_t magic; uint16_t version; uint16_t header_size; } gcl_rs_fatbin_hdr;
typedef struct { uint64_t payload_offset; uint64_t payload_size; uint64_t uncompressed_size; uint32_t header_size; uint32_t compressed_size; uint32_t arch; uint16_t kind; uint8_t compression; uint8_t has_elf_magic; } gcl_rs_fatbin_rec;
typedef struct { uint32_t scheduled, streams, waves, heads, joins, fused_1_to_1, fused_n_to_1, nb1, nb2, nb3p; } gcl_rs_dag_stats;
extern uint32_t gcl_cuda_rs_fatbin_detect(const uint8_t *data, size_t len);
extern int32_t gcl_cuda_rs_fatbin_wrapper_target(const uint8_t *data, size_t len, uint64_t *out_ptr);
extern int32_t gcl_cuda_rs_fatbin_parse_header(const uint8_t *data, size_t len, gcl_rs_fatbin_hdr *out_hdr);
extern int32_t gcl_cuda_rs_fatbin_select_cubin(const uint8_t *data, size_t len, uint32_t max_arch, gcl_rs_fatbin_rec *out_rec);
extern int32_t gcl_cuda_rs_fatbin_probe_lazy(const uint8_t *data, size_t len, uint32_t max_arch, gcl_rs_fatbin_rec *out_rec);
typedef struct { uint16_t e_type, e_machine; uint32_t e_flags; uint64_t e_shoff; uint16_t e_shentsize, e_shnum, e_shstrndx, sm_arch, virtual_sm; uint8_t is_cuda, _pad; } gcl_rs_elf64_hdr;
extern size_t gcl_cuda_rs_fatbin_span_len(const uint8_t *hdr, size_t len);
extern int32_t gcl_cuda_rs_looks_like_ptx(const uint8_t *buf, size_t max_scan);
extern uint32_t gcl_cuda_rs_container_classify(const uint8_t *buf, size_t len);
extern int32_t gcl_cuda_rs_elf64_parse_header(const uint8_t *data, size_t len, gcl_rs_elf64_hdr *out_hdr);
extern int32_t gcl_cuda_rs_dag_schedule_run(const uint8_t *streams, const int32_t *max_xdep, uint64_t *out_descs, size_t run_len, uint32_t base_off, int32_t dep_join, gcl_rs_dag_stats *out_stats);
typedef struct { uint32_t seg_off; uint32_t push_words; uint64_t push_va; uint32_t k9_idx; uint32_t _pad; } gcl_rs_k9_seg_in;
typedef struct { uint32_t new_tag; uint32_t new_put; uint32_t new_rslot; uint32_t emitted; } gcl_rs_k9_emit_out;
extern int32_t gcl_cuda_rs_dag_emit_k9_chain(const gcl_rs_k9_seg_in *segs, size_t count, uint32_t prev_tag, uint32_t next_put, uint32_t rslot, uint32_t gr_ring_cap, uint64_t va_sem, uint64_t gslot_base_va, uint32_t *gslot_base_cpu, uint64_t *ring_cpu, uint32_t *out_tags, uint32_t *out_rslots, gcl_rs_k9_emit_out *out_res);
extern uint64_t gcl_cuda_rs_pb_gpfifo_entry(uint64_t va, uint32_t words);
extern size_t gcl_cuda_rs_pb_emit_sem_execute(uint32_t *out, size_t out_cap, uint64_t va, uint32_t payload, uint32_t flags);
extern size_t gcl_cuda_rs_pb_emit_w32_batch(uint32_t *out, size_t out_cap, const uint64_t *vas, const uint32_t *vals, size_t count, uint32_t flags, uint64_t fence_va, uint32_t fence_tag);
extern size_t gcl_cuda_rs_pb_emit_pcas2_launch(uint32_t *out, size_t out_cap, uint64_t qmd_va, uint64_t sem_va, uint32_t tag, uint32_t flags);
typedef struct {
    uint32_t block[3];
    uint32_t grid[3];
    uint32_t shared_bytes;
    uint32_t regs_packed;
    uint32_t lmem_bytes;
    uint32_t max_smem;
    uint32_t target_smem_cfg;
    uint32_t data_dirty;
    uint32_t is_first;
    uint32_t is_last;
    uint32_t sass_ver;
    uint64_t cb0_va;
    uint64_t next_qmd_va;
    uint64_t sem_va;
    uint32_t sem_tag;
    uint32_t code_bytes;
    uint64_t code_va;
    uint64_t cb2_va;
    uint32_t cb2_bytes;
    uint32_t cb3_bytes;
    uint64_t cb3_va;
    uint64_t cb4_va;
    uint32_t cb4_bytes;
    uint32_t cb0_size_bytes;
} gcl_rs_um_qmd_spec;
typedef uint64_t (*gcl_rs_sym_resolve_cb)(void *ud, const char *sym_name);
extern uint32_t gcl_cuda_rs_patch_sass_relocs(const uint8_t *rel_bytes, size_t rel_len, size_t entsize, int32_t is_rela, const uint8_t *symtab, size_t symtab_len, size_t sym_entsize, const uint8_t *strtab, size_t strtab_len, uint8_t *text, size_t text_len, gcl_rs_sym_resolve_cb resolve_cb, void *ud);
extern size_t gcl_cuda_rs_elf64_image_extent(const uint8_t *cubin, size_t max_len);
extern uint32_t gcl_cuda_rs_patch_cb4_relocs(const uint8_t *rel_bytes, size_t rel_len, size_t entsize, int32_t is_rela, const uint8_t *symtab, size_t symtab_len, size_t sym_entsize, const uint8_t *strtab, size_t strtab_len, uint8_t *cb4, size_t cb4_len, gcl_rs_sym_resolve_cb resolve_cb, void *ud);
extern uint32_t gcl_cuda_rs_elf_info_param_cbank_off(const uint8_t *data, size_t len);
typedef char gcl_rs_um_qmd_spec_size_check[(sizeof(gcl_rs_um_qmd_spec) == 144) ? 1 : -1];
extern int32_t gcl_cuda_rs_um_cb0_fill(uint8_t *cb_bytes, size_t cb_len, const uint32_t *block, const uint32_t *grid, uint64_t va_cb, const uint8_t *params, size_t param_bytes);
extern int32_t gcl_cuda_rs_um_qmd_build_node(uint32_t *qmd, size_t qmd_words, const gcl_rs_um_qmd_spec *spec);
extern void gcl_cuda_rs_bloom_add(uint64_t *bloom, uint64_t h);
extern int32_t gcl_cuda_rs_bloom_may_have(const uint64_t *bloom, uint64_t h);
extern size_t gcl_cuda_rs_peer_chunk(size_t remaining, size_t stride, int32_t pinned, size_t max_chunk);
typedef struct { int32_t cc_major, cc_minor, max_threads_per_sm, max_smem_per_sm, max_smem_optin, max_blocks_per_sm; } gcl_rs_arch_profile;
typedef struct { int32_t clk_khz, mclk_khz, sm_count, bus_width, l2_bytes, max_threads_per_sm, max_smem_per_sm, max_smem_optin, max_blocks_per_sm, cc_major, cc_minor; uint32_t bdf; } gcl_rs_dev_attr_info;
typedef struct { uint32_t action, prog_id, grid_x, block_x, param_bytes, pad; uint8_t params[32]; } gcl_rs_fuse_plan;
typedef struct { uint64_t st_value, st_size, sec_offset, sec_size; uint32_t sec_type; uint16_t st_shndx; uint8_t st_info, is_constant3; } gcl_rs_elf64_sym;
typedef char gcl_rs_kparam_size_check[(sizeof(gcl_kparam) == 6) ? 1 : -1];
typedef char gcl_rs_arch_profile_size_check[(sizeof(gcl_rs_arch_profile) == 24) ? 1 : -1];
typedef char gcl_rs_dev_attr_info_size_check[(sizeof(gcl_rs_dev_attr_info) == 48) ? 1 : -1];
typedef char gcl_rs_fuse_plan_size_check[(sizeof(gcl_rs_fuse_plan) == 56) ? 1 : -1];
typedef char gcl_rs_elf64_sym_size_check[(sizeof(gcl_rs_elf64_sym) == 40) ? 1 : -1];
extern int32_t gcl_cuda_rs_arch_profile_for_boot0(uint32_t boot0, gcl_rs_arch_profile *out_prof);
extern int32_t gcl_cuda_rs_format_gpu_name(uint16_t vid, uint16_t did, uint8_t *out_buf, size_t out_cap, int32_t *out_clk_khz, int32_t *out_mclk_khz);
extern int32_t gcl_cuda_rs_format_pci_bus_id(uint32_t bdf, uint8_t *out_buf, size_t out_cap);
extern int32_t gcl_cuda_rs_make_device_luid(uint32_t domain, uint32_t bus, uint32_t dev, uint32_t func, uint32_t ordinal, uint8_t *out_luid);
extern uint32_t gcl_cuda_rs_gfx_register(int32_t dev, uint32_t kind, uint64_t host_handle, uint64_t backing_ptr, size_t backing_size, uint64_t backing_array, uint32_t flags, uint64_t *out_handle);
extern uint32_t gcl_cuda_rs_gfx_set_map_flags(uint64_t res_handle, uint32_t flags);
extern uint32_t gcl_cuda_rs_gfx_map_resources(const uint64_t *handles, uint32_t count);
extern uint32_t gcl_cuda_rs_gfx_unmap_resources(const uint64_t *handles, uint32_t count);
extern uint32_t gcl_cuda_rs_gfx_unregister(uint64_t res_handle);
extern uint32_t gcl_cuda_rs_gfx_get_mapped_pointer(uint64_t res_handle, uint64_t *out_ptr, size_t *out_size);
extern uint32_t gcl_cuda_rs_gfx_get_subresource_mapped_array(uint64_t res_handle, uint32_t array_idx, uint32_t mip_idx, uint64_t *out_array);
extern int32_t gcl_cuda_rs_device_get_attribute(const gcl_rs_dev_attr_info *info, int32_t attrib);
extern int32_t gcl_cuda_rs_calc_occupancy_blocks(int32_t max_thr, int32_t max_blk, int32_t max_smem, uint32_t regs, uint32_t static_smem, int32_t block_size, uint64_t dynamic_smem);
extern uint32_t gcl_cuda_rs_elf64_populate_sym_bloom(const uint8_t *elf, size_t elf_len, uint64_t *bloom2);
extern int32_t gcl_cuda_rs_elf64_find_symbol(const uint8_t *elf, size_t elf_len, const uint8_t *name, size_t name_len, gcl_rs_elf64_sym *out_sym);
extern void gcl_cuda_rs_pack_launch_params(uint8_t *out_params, size_t out_cap, const gcl_kparam *kparams, uint32_t nparams, const void *const *kernel_params, const void *const *extra, uint32_t *io_param_bytes);
typedef struct { uint32_t gx, gy, gz, bx, by, bz, dyn_smem, static_smem, cluster_x, cluster_y, cluster_z; int32_t cc_major, cc_minor; uint32_t max_smem_override, non_portable_cluster, pad; } gcl_rs_launch_dims;
typedef struct { uint32_t cboff, param_bytes, total_cb0; } gcl_rs_ext_cb0_layout;
typedef struct { uint64_t va; int32_t dev, pad; } gcl_rs_glob_evict;
typedef char gcl_rs_launch_dims_size_check[(sizeof(gcl_rs_launch_dims) == 64) ? 1 : -1];
typedef char gcl_rs_ext_cb0_layout_size_check[(sizeof(gcl_rs_ext_cb0_layout) == 12) ? 1 : -1];
typedef char gcl_rs_glob_evict_size_check[(sizeof(gcl_rs_glob_evict) == 16) ? 1 : -1];
extern int32_t gcl_cuda_rs_validate_launch_dims(const gcl_rs_launch_dims *dims);
extern int32_t gcl_cuda_rs_parse_launch_attrs(const void *attrs, uint32_t num_attrs, uint32_t *out_cx, uint32_t *out_cy, uint32_t *out_cz, uint32_t *out_non_portable);
extern int32_t gcl_cuda_rs_ext_cb0_layout(uint32_t param_cbank_off, uint32_t param_bytes, gcl_rs_ext_cb0_layout *out);
extern int32_t gcl_cuda_rs_validate_const3_sym(const gcl_rs_elf64_sym *sym, size_t cubin_len);
extern int32_t gcl_cuda_rs_global_init_copy_range(const gcl_rs_elf64_sym *sym, size_t cubin_len, size_t *out_off, size_t *out_len);
extern int32_t gcl_cuda_rs_glob_cache_lookup(uint64_t mod_handle, int32_t dev, const uint8_t *name, size_t name_len, uint64_t *out_va, size_t *out_sz);
extern int32_t gcl_cuda_rs_glob_cache_insert(uint64_t mod_handle, int32_t dev, const uint8_t *name, size_t name_len, uint64_t va, size_t sz);
extern size_t gcl_cuda_rs_glob_cache_drain_module(uint64_t mod_handle, gcl_rs_glob_evict *out_evict, size_t cap);
extern int32_t gcl_cuda_rs_translate_uva_host_params(uint8_t *params, size_t param_bytes, const gcl_kparam *kparams, uint32_t nparams, const void *pins, size_t pin_len, int32_t dev, uint64_t host_lo, uint64_t host_hi);
extern void gcl_cuda_rs_uva_clear(void);
extern int32_t gcl_cuda_rs_uva_insert(uint32_t slot, int32_t dev, uint64_t host_base, uint64_t len, uint64_t gpu_va, uint32_t flags);
extern int32_t gcl_cuda_rs_uva_remove_slot(uint32_t slot);
extern int32_t gcl_cuda_rs_uva_lookup_host(int32_t dev, uint64_t host_ptr, uint64_t len, uint64_t *out_gpu_va, uint64_t *out_host_base);
extern int32_t gcl_cuda_rs_uva_lookup_gpu(int32_t dev, uint64_t gpu_va, uint64_t len, uint64_t *out_host_ptr, uint32_t *out_flags);
extern int32_t gcl_cuda_rs_uva_bounds(uint64_t *out_host_lo, uint64_t *out_host_hi, uint64_t *out_port_gpu_lo, uint64_t *out_port_gpu_hi);

typedef struct {
    int32_t src_dev;
    int32_t dst_dev;
    uint64_t dst_bar1_pa;
    uint64_t dst_bar1_mapped_base;
    uint64_t dst_bar1_mapped_bytes;
    int32_t env_override;
} gcl_rs_peer_caps_in;
typedef char gcl_rs_peer_caps_in_size_check[(sizeof(gcl_rs_peer_caps_in) == 40) ? 1 : -1];
extern int32_t gcl_cuda_rs_peer_can_access(const gcl_rs_peer_caps_in *inp);
extern int32_t gcl_cuda_rs_peer_get_attribute(const gcl_rs_peer_caps_in *inp, int32_t attrib, int32_t *out_val);
extern int32_t gcl_cuda_rs_peer_import_offset(uint64_t vram_pa, uint64_t len, uint64_t bar1_pa, uint64_t bar1_mapped_base, uint64_t bar1_mapped_bytes, uint32_t src_slot, uint32_t dst_slot, uint64_t *out_peer_pa);
extern uint64_t gcl_cuda_rs_alloc_prefer_bar1(uint64_t bytesize, int32_t ndevs, uint64_t peer_enabled_mask, int32_t peer_prefer_bar1, uint64_t bar1_mapped_bytes, uint64_t vram_bytes);
extern int32_t gcl_cuda_rs_peer_p2p_supported(uint32_t boot0);

typedef struct {
    uint32_t wait_flags;
    int32_t ev_dev;
    int32_t stream_dev;
    uint32_t flags;
} gcl_rs_event_wait_in;
typedef char gcl_rs_event_wait_in_size_check[(sizeof(gcl_rs_event_wait_in) == 16) ? 1 : -1];
enum {
    GCL_RS_EV_WAIT_NOOP            = 0U,
    GCL_RS_EV_WAIT_CACHE_INV       = 1U,
    GCL_RS_EV_WAIT_GPU_PEER_SEM    = 2U,
    GCL_RS_EV_WAIT_CPU_SYNC        = 3U,
    GCL_RS_EV_WAIT_INVALID_HANDLE  = 4U
};
enum {
    GCL_RS_EV_IN_RECORDED          = 1U << 0,
    GCL_RS_EV_IN_COMPLETE          = 1U << 1,
    GCL_RS_EV_IN_SAME_STREAM       = 1U << 2,
    GCL_RS_EV_IN_HAS_IPC           = 1U << 3,
    GCL_RS_EV_IN_HAS_HOST_PENDING  = 1U << 4,
    GCL_RS_EV_IN_HAS_CE_TAG        = 1U << 5,
    GCL_RS_EV_IN_GR_DONE           = 1U << 6,
    GCL_RS_EV_IN_CE_DONE           = 1U << 7,
    GCL_RS_EV_IN_PEER_SEM_VALID    = 1U << 8,
    GCL_RS_EV_IN_PEER_SEM_SIGNALED = 1U << 9,
    GCL_RS_EV_IN_CAN_GPU_PEER_WAIT = 1U << 10,
    GCL_RS_EV_IN_VALID_HANDLE      = 1U << 11
};
extern int32_t gcl_cuda_rs_event_validate_create(uint32_t flags);
extern int32_t gcl_cuda_rs_event_elapsed_ms(uint64_t start_ticks, uint64_t end_ticks, uint64_t qpc_freq, int32_t start_dev, int32_t end_dev, int32_t start_recorded, int32_t end_recorded, uint32_t start_flags, uint32_t end_flags, float *out_ms);
extern uint32_t gcl_cuda_rs_event_wait_plan(const gcl_rs_event_wait_in *inp);

typedef struct {
    uint64_t info_log_buf;
    uint64_t error_log_buf;
    uint32_t info_log_size;
    uint32_t error_log_size;
    uint32_t target_sm;
    uint32_t opt_level;
    uint32_t max_registers;
    uint32_t threads_per_block;
    uint32_t fallback_strategy;
    uint32_t cache_mode;
    uint32_t flags_mask;
    uint32_t parsed_count;
} gcl_rs_jit_options;
typedef char gcl_rs_jit_options_size_check[(sizeof(gcl_rs_jit_options) == 56) ? 1 : -1];
extern int32_t gcl_cuda_rs_ctx_stream_priority_range(int32_t *out_least, int32_t *out_greatest);
extern int32_t gcl_cuda_rs_ctx_event_validate_record_flags(uint32_t flags);
extern int32_t gcl_cuda_rs_ctx_event_elapsed_ms(uint64_t start_ticks, uint64_t end_ticks, uint64_t qpc_freq, int32_t start_dev, int32_t end_dev, int32_t start_recorded, int32_t end_recorded, int32_t start_complete, int32_t end_complete, uint32_t start_flags, uint32_t end_flags, float *out_ms);
extern int32_t gcl_cuda_rs_pctx_retain(int32_t dev, int32_t ndevs, uint32_t *out_refcount);
extern int32_t gcl_cuda_rs_pctx_release(int32_t dev, int32_t ndevs, uint32_t *out_refcount, int32_t *out_became_inactive);
extern int32_t gcl_cuda_rs_pctx_set_flags(int32_t dev, int32_t ndevs, uint32_t flags);
extern int32_t gcl_cuda_rs_pctx_reset(int32_t dev, int32_t ndevs);
extern int32_t gcl_cuda_rs_pctx_get_state(int32_t dev, int32_t ndevs, uint32_t *out_flags, int32_t *out_active);
extern int32_t gcl_cuda_rs_jit_parse_options(uint32_t num_options, const uint32_t *options, const uint64_t *option_values, gcl_rs_jit_options *out);

typedef struct {
    size_t w, h, d;
    int fmt;
    unsigned int chans, flags;
    uint32_t _pad;
    CUdeviceptr dptr;
} gcl_rs_array_view;
typedef char gcl_rs_array_view_size_check[(sizeof(gcl_rs_array_view) == 48) ? 1 : -1];
typedef struct {
    size_t width, height, depth, pitch, total_bytes;
    uint32_t channels, format, flags, _pad;
} gcl_rs_array_plan;
typedef char gcl_rs_array_plan_size_check[(sizeof(gcl_rs_array_plan) == 56) ? 1 : -1];
typedef struct {
    uint64_t handle;
    uint32_t tic_idx, tsc_idx, upload_hw, _pad;
    uint32_t blob[16];
} gcl_rs_tex_create_out;
typedef char gcl_rs_tex_create_out_size_check[(sizeof(gcl_rs_tex_create_out) == 88) ? 1 : -1];
typedef struct {
    uint32_t tic_idx, upload_hw;
    uint32_t blob[16];
} gcl_rs_surf_create_out;
typedef char gcl_rs_surf_create_out_size_check[(sizeof(gcl_rs_surf_create_out) == 72) ? 1 : -1];
extern int32_t gcl_cuda_rs_tex_obj_create(int32_t dev_idx, const uint8_t *res_desc, const uint8_t *tex_desc, const uint8_t *view_desc, const gcl_rs_array_view *arr_view, gcl_rs_tex_create_out *out);
extern int32_t gcl_cuda_rs_tex_obj_destroy(uint64_t tex_handle);
extern int32_t gcl_cuda_rs_tex_obj_get_res_desc(uint64_t tex_handle, uint8_t *out_desc80);
extern int32_t gcl_cuda_rs_tex_obj_get_tex_desc(uint64_t tex_handle, uint8_t *out_desc80);
extern int32_t gcl_cuda_rs_tex_obj_get_view_desc(uint64_t tex_handle, uint8_t *out_desc80);
extern int32_t gcl_cuda_rs_surf_obj_prepare(int32_t dev_idx, const uint8_t *res_desc, const gcl_rs_array_view *arr_view, gcl_rs_surf_create_out *out);
extern void gcl_cuda_rs_surf_obj_release(uint32_t tic_idx);
extern int32_t gcl_cuda_rs_array_plan_create(size_t width, size_t height, size_t depth, uint32_t fmt, uint32_t channels_raw, uint32_t flags, gcl_rs_array_plan *out_plan);
extern int32_t gcl_cuda_rs_array_plan_mipmap(size_t width, size_t height, size_t depth, uint32_t fmt, uint32_t channels_raw, uint32_t flags, uint32_t num_levels, gcl_rs_array_plan *out_levels16);
static int gcl_auto_translate_uva_buf(int dev, CUfunction fn, uint8_t *pbuf, size_t pbytes);
static int gcl_auto_translate_uva_params(int dev, CUfunction fn, GCL6_LAUNCH_EX *ex);
static int gcl_ext_cb_alloc_slot(int dev, uint8_t **out_cpu, uint64_t *out_va);
static CUresult gcl_pin_uva_on_dev(int dev, void *p, size_t bytesize, unsigned int flags);
static uint64_t find_uva_va(const void *p, size_t len, int dev);
extern int32_t gcl_cuda_rs_graph_edit_edges(uint32_t *edges, size_t edges_cap, uint32_t *io_edge_count, uint32_t *delta, size_t delta_len, int32_t remove_edges);
extern int32_t gcl_cuda_rs_graph_validate_node_ref(const void *graph, const void *refs_base, uint32_t node_count, const void *handle);
extern int32_t gcl_cuda_rs_graph_edge_add_sorted(uint32_t *edges, size_t edges_cap, uint32_t *io_edge_count, uint32_t *delta, size_t delta_len);
extern int32_t gcl_cuda_rs_graph_edge_remove_sorted(uint32_t *edges, size_t edges_cap, uint32_t *io_edge_count, uint32_t *delta, size_t delta_len);
extern size_t gcl_cuda_rs_pb_emit_um_batch(uint32_t *out, size_t out_cap, int32_t need_prev_wait, uint64_t va_sem, uint32_t prev_tag, int32_t need_ce2_wait, uint64_t va_ce2_sem, uint32_t ce2_pend, int32_t need_state, uint32_t compute_class, uint64_t lmem_va, uint64_t lmem_tpc, int32_t has_tex, uint64_t va_tsc, uint64_t va_tic, uint64_t va_qmd_head);
extern int32_t gcl_cuda_rs_fuse_d2d_1d(uint64_t src_va, uint64_t dst_va, uint64_t len, gcl_rs_fuse_plan *out_plan);
extern int32_t gcl_cuda_rs_fuse_d2d_2d(uint64_t src_va, uint64_t dst_va, uint32_t sp, uint32_t dp, uint32_t w, uint32_t h, gcl_rs_fuse_plan *out_plan);
extern int32_t gcl_cuda_rs_fuse_zero_memset(uint64_t zero_src_va, uint64_t dst_va, uint64_t len_bytes, uint64_t max_zero_bytes, gcl_rs_fuse_plan *out_plan);
typedef struct {
    uint64_t reserved_cur;
    uint64_t reserved_high;
    uint64_t used_cur;
    uint64_t used_high;
} gcl_rs_mempool_stats;
typedef struct {
    size_t lead;
    uint64_t aligned_off;
    size_t padded_len;
} gcl_rs_align16_window;
typedef struct {
    size_t src_pitch;
    size_t dst_pitch;
    size_t row_bytes;
    size_t height;
    int32_t is_contiguous;
    size_t total_bytes;
} gcl_rs_memcpy2d_plan;
typedef struct {
    size_t src_pitch;
    size_t dst_pitch;
    size_t src_slice_pitch;
    size_t dst_slice_pitch;
    size_t row_bytes;
    size_t height;
    size_t depth;
    int32_t is_contiguous_2d;
    int32_t is_contiguous_3d;
    size_t total_bytes;
} gcl_rs_memcpy3d_plan;
extern int32_t gcl_cuda_rs_check_wait_cond32(uint32_t cur, uint32_t val, uint32_t flags);
extern void gcl_cuda_rs_mempool_on_alloc(gcl_rs_mempool_stats *stats, uint64_t bytes);
extern void gcl_cuda_rs_mempool_on_free(gcl_rs_mempool_stats *stats, uint64_t bytes);
extern int32_t gcl_cuda_rs_mempool_reset_high(gcl_rs_mempool_stats *stats, int32_t attr);
extern int32_t gcl_cuda_rs_compute_align16_window(uint64_t off, size_t byte_count, uint64_t buf_len, gcl_rs_align16_window *out);
extern int32_t gcl_cuda_rs_plan_memcpy2d(size_t width_in_bytes, size_t height, size_t src_pitch, size_t dst_pitch, gcl_rs_memcpy2d_plan *out);
extern int32_t gcl_cuda_rs_plan_memcpy3d(size_t width_in_bytes, size_t height, size_t depth, size_t src_pitch, size_t src_height, size_t dst_pitch, size_t dst_height, gcl_rs_memcpy3d_plan *out);
typedef struct {
    uint64_t dst_off;
    uint64_t len;
    uint32_t src_kind;
    uint32_t pad;
} gcl_rs_memset_step;
typedef char gcl_rs_memset_step_size_check[(sizeof(gcl_rs_memset_step) == 24) ? 1 : -1];
extern uint32_t gcl_cuda_rs_array_bpe(int32_t fmt);
extern uint32_t gcl_cuda_rs_plan_d2d_2d_overlap(uint64_t sd, uint64_t dd, size_t sp, size_t dp, size_t width, size_t height);
extern int32_t gcl_cuda_rs_plan_memset2d(uint64_t dst, size_t pitch, size_t width, size_t height, size_t elem_bytes, int32_t *out_is_contiguous, uint64_t *out_total_elems);
extern uint32_t gcl_cuda_rs_plan_memset_doubling(size_t bytes, int32_t is_zero, size_t zero_slice_bytes, size_t nonzero_seed_bytes, gcl_rs_memset_step *out_steps, size_t out_cap);
typedef struct {
    uint64_t core_va;
    size_t head_bytes;
    size_t core_bytes;
    size_t tail_bytes;
    uint32_t vec4_count;
    uint32_t gx;
    uint32_t bx;
    int32_t is_fully_aligned;
} gcl_rs_memset_gr_async_plan;
typedef char gcl_rs_memset_gr_async_plan_size_check[(sizeof(gcl_rs_memset_gr_async_plan) == 48) ? 1 : -1];
extern int32_t gcl_cuda_rs_plan_memset_gr_async(uint64_t dst_va, uint64_t off, uint64_t buf_len, size_t bytes, gcl_rs_memset_gr_async_plan *out);
#define GCL_RS_PEER3D_EMPTY  0U
#define GCL_RS_PEER3D_1D     1U
#define GCL_RS_PEER3D_PLANES 2U
#define GCL_RS_PEER3D_ROWS   3U
typedef struct {
    uint64_t src_base;
    uint64_t src_off;
    uint64_t src_buf_len;
    size_t src_x;
    size_t src_y;
    size_t src_z;
    size_t src_pitch;
    size_t src_height;
    uint64_t dst_base;
    uint64_t dst_off;
    uint64_t dst_buf_len;
    size_t dst_x;
    size_t dst_y;
    size_t dst_z;
    size_t dst_pitch;
    size_t dst_height;
    size_t width_in_bytes;
    size_t height;
    size_t depth;
} gcl_rs_memcpy3d_peer_in;
typedef struct {
    uint64_t src_first;
    uint64_t dst_first;
    size_t src_slice_stride;
    size_t dst_slice_stride;
    size_t lines_per_slice;
    size_t line_bytes;
    size_t depth;
    size_t total_bytes;
    uint32_t mode;
    uint32_t pad;
} gcl_rs_memcpy3d_peer_plan;
typedef char gcl_rs_memcpy3d_peer_in_size_check[(sizeof(gcl_rs_memcpy3d_peer_in) == 152) ? 1 : -1];
typedef char gcl_rs_memcpy3d_peer_plan_size_check[(sizeof(gcl_rs_memcpy3d_peer_plan) == 72) ? 1 : -1];
extern int32_t gcl_cuda_rs_plan_memcpy3d_peer(const gcl_rs_memcpy3d_peer_in *inp, gcl_rs_memcpy3d_peer_plan *out);

#define GCL_RS_UM_OK            0U
#define GCL_RS_UM_REJ_N32       1U
#define GCL_RS_UM_REJ_TLB_DIRTY 2U
#define GCL_RS_UM_REJ_PRECOND   3U
#define GCL_RS_UM_REJ_LMEM_OVF  4U
#define GCL_RS_UM_REJ_NOCODE    5U
#define GCL_RS_UM_REJ_NOLM      6U
#define GCL_RS_UM_REJ_PARAM_B   7U

typedef struct {
    uint32_t lmem_bytes;
    uint32_t prog_id;
    uint32_t param_bytes;
    uint32_t pad;
    uint64_t code_va;
    uint64_t ext_cb_va;
} gcl_rs_um_batch_item_meta;
typedef char gcl_rs_um_batch_item_meta_size_check[(sizeof(gcl_rs_um_batch_item_meta) == 32) ? 1 : -1];

typedef struct {
    uint32_t no_um_env;
    uint32_t um_ready;
    uint64_t push_va;
    uint32_t push_bytes;
    uint32_t cb_bytes;
    uint32_t qmd_bytes;
    uint32_t um_userd_sel;
    uint32_t state_userd_sel;
    uint32_t state_flags;
    uint32_t lmem_per_thr;
    uint32_t copy_regs;
    uint64_t lmem_va;
    uint64_t copy_code_va;
    uint32_t n_items;
    uint32_t pad;
} gcl_rs_um_precond;
typedef char gcl_rs_um_precond_size_check[(sizeof(gcl_rs_um_precond) == 72) ? 1 : -1];

typedef struct {
    uint32_t can_um;
    uint32_t reject_code;
    uint32_t reject_idx;
    uint32_t need_ext_sync;
} gcl_rs_um_eligibility;
typedef char gcl_rs_um_eligibility_size_check[(sizeof(gcl_rs_um_eligibility) == 16) ? 1 : -1];

typedef struct {
    uint32_t slot_base;
    uint32_t push_slot;
    uint32_t wait_tag;
    uint32_t max_wait_ms;
} gcl_rs_um_batch_alloc;
typedef char gcl_rs_um_batch_alloc_size_check[(sizeof(gcl_rs_um_batch_alloc) == 16) ? 1 : -1];

typedef struct {
    uint32_t tag;
    uint32_t put_idx;
    uint32_t next_put;
    uint32_t wrapped;
} gcl_rs_um_tag_step;
typedef char gcl_rs_um_tag_step_size_check[(sizeof(gcl_rs_um_tag_step) == 16) ? 1 : -1];

typedef struct {
    uint32_t state_bank_flag;
    uint32_t update_bt0;
    uint32_t update_bt1;
    uint32_t new_slot_cursor;
    uint32_t new_push_cursor;
    uint32_t tag;
} gcl_rs_um_commit_out;
typedef char gcl_rs_um_commit_out_size_check[(sizeof(gcl_rs_um_commit_out) == 24) ? 1 : -1];

extern int32_t gcl_cuda_rs_ring_check_eligible(const gcl_rs_um_precond *pre, const gcl_rs_um_batch_item_meta *items, uint32_t n_items, gcl_rs_um_eligibility *out);
extern int32_t gcl_cuda_rs_ring_prepare_batch(gcl_rs_um_ring_state *st, uint64_t um_epoch, uint32_t state_tag, uint32_t bt0, uint32_t bt1, uint32_t n, int32_t has_ext_cb, gcl_rs_um_batch_alloc *out);
extern int32_t gcl_cuda_rs_ring_prepare_batch_ex(gcl_rs_um_ring_state *st, uint64_t um_epoch, uint32_t state_tag, uint32_t bt0, uint32_t bt1, uint32_t n, int32_t has_ext_cb, uint32_t cap_slots, uint32_t cap_push, int32_t shared_kmd_banks, gcl_rs_um_batch_alloc *out);
extern int32_t gcl_cuda_rs_ring_step_tag(gcl_rs_um_ring_state *st, uint32_t prev_tag, uint32_t cur_put, gcl_rs_um_tag_step *out);
extern int32_t gcl_cuda_rs_ring_commit_batch(gcl_rs_um_ring_state *st, uint32_t slot_base, uint32_t push_slot, uint32_t n, uint32_t tag, const int32_t *ext_cb_slots, uint32_t ext_cb_len, gcl_rs_um_commit_out *out);
extern int32_t gcl_cuda_rs_ring_commit_batch_ex(gcl_rs_um_ring_state *st, uint32_t slot_base, uint32_t push_slot, uint32_t n, uint32_t tag, const int32_t *ext_cb_slots, uint32_t ext_cb_len, uint32_t cap_slots, uint32_t cap_push, int32_t shared_kmd_banks, gcl_rs_um_commit_out *out);
extern int32_t gcl_cuda_rs_ring_alloc_ext_cb(gcl_rs_um_ring_state *st, uint32_t *out_slot, uint32_t *out_wait_tag);

typedef struct {
    uint64_t pb_va;
    uint32_t pb_words;
    uint32_t gp_put;
    uint32_t gp_count;
    uint32_t pad;
} gcl_rs_gpfifo_publish_in;
typedef char gcl_rs_gpfifo_publish_in_size_check[(sizeof(gcl_rs_gpfifo_publish_in) == 24) ? 1 : -1];

typedef struct {
    uint64_t entry;
    uint32_t slot_idx;
    uint32_t next_gp_put;
    uint32_t ok;
    uint32_t pad;
} gcl_rs_gpfifo_publish_out;
typedef char gcl_rs_gpfifo_publish_out_size_check[(sizeof(gcl_rs_gpfifo_publish_out) == 24) ? 1 : -1];

extern int32_t gcl_cuda_rs_um_gpfifo_publish(const gcl_rs_gpfifo_publish_in *inp, gcl_rs_gpfifo_publish_out *out);

#define GCL_RS_H2D_RING_FLG_UM_READY    (1U << 0)
#define GCL_RS_H2D_RING_FLG_HAS_SEM     (1U << 1)
#define GCL_RS_H2D_RING_FLG_TRACK_BANK  (1U << 2)
#define GCL_RS_H2D_RING_SYNC_NONE       0U
#define GCL_RS_H2D_RING_SYNC_GR_TAG     1U
#define GCL_RS_H2D_RING_SYNC_UNTRACKED  2U

typedef struct {
    uint32_t cur_bank;
    uint32_t cur_off;
    uint32_t bank_bytes;
    uint32_t flags;
    uint64_t req_bytes;
    uint32_t ce2_tag[2];
    uint32_t gr_tag[2];
    uint32_t sem_cur;
    uint32_t pad;
} gcl_rs_h2d_ring_alloc_in;
typedef char gcl_rs_h2d_ring_alloc_in_size_check[(sizeof(gcl_rs_h2d_ring_alloc_in) == 48) ? 1 : -1];

typedef struct {
    uint32_t ok;
    uint32_t wrapped;
    uint32_t bank;
    uint32_t offset_in_bank;
    uint32_t rel_offset;
    uint32_t aligned_bytes;
    uint32_t next_off;
    uint32_t wait_ce2_tag;
    uint32_t need_gr_sync;
    uint32_t clear_gr_tag;
    uint32_t invalidate_l1_l2;
    uint32_t pad;
} gcl_rs_h2d_ring_alloc_out;
typedef char gcl_rs_h2d_ring_alloc_out_size_check[(sizeof(gcl_rs_h2d_ring_alloc_out) == 48) ? 1 : -1];

typedef struct {
    uint32_t ok;
    uint32_t flush_before;
    uint32_t start_idx;
    uint32_t new_cnt;
    uint32_t flush_after;
    uint32_t pad;
} gcl_rs_w32_append_plan;
typedef char gcl_rs_w32_append_plan_size_check[(sizeof(gcl_rs_w32_append_plan) == 24) ? 1 : -1];

extern int32_t gcl_cuda_rs_h2d_ring_plan_alloc(const gcl_rs_h2d_ring_alloc_in *inp, gcl_rs_h2d_ring_alloc_out *out);
extern int32_t gcl_cuda_rs_w32_plan_append(uint32_t cur_cnt, uint32_t add_cnt, uint32_t cap, gcl_rs_w32_append_plan *out);

#define GCL_RS_H2D_ROUTE_NOOP        0U
#define GCL_RS_H2D_ROUTE_W32         1U
#define GCL_RS_H2D_ROUTE_CE2_NB      2U
#define GCL_RS_H2D_ROUTE_UVA         3U
#define GCL_RS_H2D_ROUTE_RING_PP     4U
#define GCL_RS_H2D_ROUTE_RING_SINGLE 5U
#define GCL_RS_H2D_ROUTE_STAGE_MDL   6U

#define GCL_RS_H2D_FLG_IN_W32_FB     (1U << 0)
#define GCL_RS_H2D_FLG_UM_READY      (1U << 1)
#define GCL_RS_H2D_FLG_PUSH_VA       (1U << 2)
#define GCL_RS_H2D_FLG_W32_ON        (1U << 3)
#define GCL_RS_H2D_FLG_CE2_LIVE      (1U << 4)
#define GCL_RS_H2D_FLG_HW_PENDING    (1U << 5)
#define GCL_RS_H2D_FLG_GR_ALL_NB     (1U << 6)
#define GCL_RS_H2D_FLG_STICKY_ERR    (1U << 7)

#define GCL_RS_H2D_RMW_HEAD          (1U << 0)
#define GCL_RS_H2D_RMW_TAIL          (1U << 1)
#define GCL_RS_H2D_RMW_STACK_PAD     (1U << 2)
#define GCL_RS_H2D_RMW_HEAP_PAD      (1U << 3)
#define GCL_RS_H2D_RMW_NEED_RING     (1U << 4)

#define GCL_RS_D2H_ROUTE_NOOP        0U
#define GCL_RS_D2H_ROUTE_UVA         1U
#define GCL_RS_D2H_ROUTE_STG         2U
#define GCL_RS_D2H_ROUTE_STAGE_MDL   3U
#define GCL_RS_D2H_ROUTE_UM_UVA      4U
#define GCL_RS_D2H_ROUTE_UM_STG      5U

#define GCL_RS_D2H_FLG_UM_GR_COPY    (1U << 0)
#define GCL_RS_D2H_FLG_BUF_VA_A16    (1U << 1)
#define GCL_RS_D2H_FLG_SRC_VA_A16    (1U << 2)

#define GCL_RS_D2H_PAD_NONE          0U
#define GCL_RS_D2H_PAD_STACK_4K      1U
#define GCL_RS_D2H_PAD_HEAP          2U

#define GCL_RS_H2DA_ROUTE_SYNC_FB    0U
#define GCL_RS_H2DA_ROUTE_W32        1U
#define GCL_RS_H2DA_ROUTE_CE2_UVA    2U
#define GCL_RS_H2DA_ROUTE_RING_CE2   3U
#define GCL_RS_H2DA_ROUTE_RING_BATCH 4U

#define GCL_RS_H2DA_FLG_W32_ON       (1U << 0)
#define GCL_RS_H2DA_FLG_UM_READY     (1U << 1)
#define GCL_RS_H2DA_FLG_PUSH_VA      (1U << 2)
#define GCL_RS_H2DA_FLG_CE2_LIVE     (1U << 3)
#define GCL_RS_H2DA_FLG_HW_PENDING   (1U << 4)
#define GCL_RS_H2DA_FLG_INDEPENDENT  (1U << 5)
#define GCL_RS_H2DA_FLG_STRM_GR_DONE (1U << 6)
#define GCL_RS_H2DA_FLG_GR_MULTI     (1U << 7)
#define GCL_RS_H2DA_FLG_GR_ALL_NB    (1U << 8)

#define GCL_RS_D2HA_ROUTE_SYNC_FB    0U
#define GCL_RS_D2HA_ROUTE_CE2_UVA    1U
#define GCL_RS_D2HA_ROUTE_BATCH_D2D  2U

#define GCL_RS_PEER_ROUTE_BAR1_DIR   1U
#define GCL_RS_PEER_ROUTE_BAR1_SLIDE 2U
#define GCL_RS_PEER_ROUTE_STG_UVA    3U
#define GCL_RS_PEER_ROUTE_STG_HOST   4U

#define GCL_RS_PEER_FLG_ACTIVE       (1U << 0)
#define GCL_RS_PEER_FLG_GRAPH_COPY   (1U << 1)
#define GCL_RS_PEER_FLG_DST_NE_CUR   (1U << 2)
#define GCL_RS_PEER_FLG_VA_LOCKED    (1U << 3)
#define GCL_RS_PEER_FLG_NO_BAR1      (1U << 4)
#define GCL_RS_PEER_FLG_SRC_UVA0     (1U << 5)
#define GCL_RS_PEER_FLG_DST_UVA0     (1U << 6)
#define GCL_RS_PEER_FLG_SRC_UVA1     (1U << 7)
#define GCL_RS_PEER_FLG_DST_UVA1     (1U << 8)
#define GCL_RS_PEER_FLG_PREFER_CE2_PUSH (1U << 9)

typedef struct {
    uint64_t dst_va;
    uint64_t off;
    uint64_t buf_len;
    uint64_t src_host_ptr;
    uint64_t byte_count;
    uint64_t uva_in;
    uint64_t unpin_cap;
    uint32_t flags;
    uint32_t nb_graph_tag;
    uint32_t ring_bank_bytes;
    uint32_t pad;
} gcl_rs_h2d_plan_in;
typedef char gcl_rs_h2d_plan_in_size_check[(sizeof(gcl_rs_h2d_plan_in) == 72) ? 1 : -1];

typedef struct {
    uint32_t route;
    uint32_t use_uva;
    uint32_t rmw_flags;
    uint32_t pad;
    uint64_t xoff;
    uint64_t send_len;
    uint64_t lead;
    uint64_t tail_rem;
} gcl_rs_h2d_plan_out;
typedef char gcl_rs_h2d_plan_out_size_check[(sizeof(gcl_rs_h2d_plan_out) == 48) ? 1 : -1];

typedef struct {
    uint64_t off;
    uint64_t buf_len;
    uint64_t dst_host_ptr;
    uint64_t byte_count;
    uint64_t uva_in;
    uint64_t unpin_cap;
    uint32_t ce2_live;
    uint32_t sticky_err;
    uint32_t um_flags;
    uint32_t pad;
} gcl_rs_d2h_plan_in;
typedef char gcl_rs_d2h_plan_in_size_check[(sizeof(gcl_rs_d2h_plan_in) == 64) ? 1 : -1];

typedef struct {
    uint32_t route;
    uint32_t pad_mode;
    uint32_t lead;
    uint32_t pad_delta;
} gcl_rs_d2h_plan_out;
typedef char gcl_rs_d2h_plan_out_size_check[(sizeof(gcl_rs_d2h_plan_out) == 16) ? 1 : -1];

typedef struct {
    uint64_t dst_va;
    uint64_t src_host_ptr;
    uint64_t byte_count;
    uint64_t uva_in;
    uint64_t stream_id;
    uint64_t last_gr_stream;
    uint32_t flags;
    uint32_t ring_bank_bytes;
} gcl_rs_h2da_plan_in;
typedef char gcl_rs_h2da_plan_in_size_check[(sizeof(gcl_rs_h2da_plan_in) == 56) ? 1 : -1];

typedef struct {
    uint32_t route;
    uint32_t need_gr_sync;
    uint32_t tail_w32_cnt;
    uint32_t can_fallback_batch;
    uint64_t n16;
    uint64_t tail_rem;
} gcl_rs_h2da_plan_out;
typedef char gcl_rs_h2da_plan_out_size_check[(sizeof(gcl_rs_h2da_plan_out) == 32) ? 1 : -1];

typedef struct {
    uint64_t dst_host_ptr;
    uint64_t src_va;
    uint64_t byte_count;
    uint32_t has_uva;
    uint32_t ce2_live;
} gcl_rs_d2ha_plan_in;
typedef char gcl_rs_d2ha_plan_in_size_check[(sizeof(gcl_rs_d2ha_plan_in) == 32) ? 1 : -1];

typedef struct {
    uint32_t route;
    uint32_t can_fallback_batch;
} gcl_rs_d2ha_plan_out;
typedef char gcl_rs_d2ha_plan_out_size_check[(sizeof(gcl_rs_d2ha_plan_out) == 8) ? 1 : -1];

typedef struct {
    uint64_t dst_vram_pa;
    uint64_t dst_off;
    uint64_t byte_count;
    uint64_t dst_bar1_pa;
    uint64_t dst_bar1_mapped_base;
    uint64_t dst_bar1_mapped_bytes;
    uint32_t flags;
    uint32_t peer_imported_count;
    uint64_t default_chunk;
} gcl_rs_peer_plan_in;
typedef char gcl_rs_peer_plan_in_size_check[(sizeof(gcl_rs_peer_plan_in) == 64) ? 1 : -1];

typedef struct {
    uint32_t route;
    uint32_t skip_dst_sync;
    uint32_t need_bar1_slide;
    uint32_t use_uva;
    uint32_t single_shot;
    uint32_t chunk_bytes;
    uint64_t bar1_off;
} gcl_rs_peer_plan_out;
typedef char gcl_rs_peer_plan_out_size_check[(sizeof(gcl_rs_peer_plan_out) == 32) ? 1 : -1];

extern int32_t gcl_cuda_rs_xfer_plan_h2d(const gcl_rs_h2d_plan_in *inp, gcl_rs_h2d_plan_out *out);
extern int32_t gcl_cuda_rs_xfer_plan_d2h(const gcl_rs_d2h_plan_in *inp, gcl_rs_d2h_plan_out *out);
extern int32_t gcl_cuda_rs_xfer_plan_h2d_async(const gcl_rs_h2da_plan_in *inp, gcl_rs_h2da_plan_out *out);
extern int32_t gcl_cuda_rs_xfer_plan_d2h_async(const gcl_rs_d2ha_plan_in *inp, gcl_rs_d2ha_plan_out *out);
extern int32_t gcl_cuda_rs_xfer_plan_peer(const gcl_rs_peer_plan_in *inp, gcl_rs_peer_plan_out *out);
extern uint32_t gcl_cuda_rs_xfer_plan_peer_leg(int32_t has_uva, uint64_t off, uint64_t len, int32_t is_write, int32_t peer_enabled, int32_t um_ready);
extern int32_t gcl_cuda_rs_xfer_plan_peer_case_b_um_gr(uint64_t src_va, uint64_t peer_dst_va, uint64_t byte_count, int32_t copy_sass_ok, int32_t um_ready, int32_t push_va_ok, int32_t no_um_gpfifo);

/* Stage 3 Rust graph_exec FFI (win/gcl_cuda_rs/src/graph_exec.rs) */
enum {
    GCL_RS_GRAPH_INST_HW_READY       = 1U << 0,
    GCL_RS_GRAPH_INST_NO_VRAM_GRAPH  = 1U << 1,
    GCL_RS_GRAPH_INST_EXPLICIT_ORDER = 1U << 2,
    GCL_RS_GRAPH_INST_NO_DAG         = 1U << 3,
    GCL_RS_GRAPH_INST_NO_GRAPH_READ  = 1U << 4,
    GCL_RS_GRAPH_INST_NO_PEER_BAR1   = 1U << 5
};
enum {
    GCL_RS_LAUNCH_PATH_HOST_REPLAY   = 0U,
    GCL_RS_LAUNCH_PATH_VRAM_GRAPH    = 1U,
    GCL_RS_LAUNCH_PATH_UM_GRAPH_RING = 2U,
    GCL_RS_LAUNCH_PATH_K9_DAG        = 3U
};
enum {
    GCL_RS_GRAPH_LP_NO_VRAM_GRAPH  = 1U << 0,
    GCL_RS_GRAPH_LP_NO_UM_GRAPH    = 1U << 1,
    GCL_RS_GRAPH_LP_NO_K9_COALESCE = 1U << 2,
    GCL_RS_GRAPH_LP_UM_READY       = 1U << 3,
    GCL_RS_GRAPH_LP_UM_HANDLES_OK  = 1U << 4
};
enum {
    GCL_RS_REPLAY_MODE_SKIP             = 0U,
    GCL_RS_REPLAY_MODE_AUX              = 1U,
    GCL_RS_REPLAY_MODE_VRAM_SEG         = 2U,
    GCL_RS_REPLAY_MODE_FAST_SINGLE      = 3U,
    GCL_RS_REPLAY_MODE_BATCH_SYNC       = 4U,
    GCL_RS_REPLAY_MODE_BATCH_ASYNC_TAIL = 5U,
    GCL_RS_REPLAY_MODE_UM_SINGLE        = 6U
};
enum {
    GCL_RS_REPLAY_FLG_RESPECT_STREAM    = (1U << 0),
    GCL_RS_REPLAY_FLG_UM_RING_READY     = (1U << 1),
    GCL_RS_REPLAY_FLG_NO_UM_GPFIFO      = (1U << 2),
    GCL_RS_REPLAY_FLG_INK_WATCH         = (1U << 3)
};
typedef struct {
    uint32_t node_count;
    int32_t  dev;
    int32_t  ndevs;
    uint32_t flags;
} gcl_rs_graph_inst_in;
typedef char gcl_rs_graph_inst_in_size_check[(sizeof(gcl_rs_graph_inst_in) == 16) ? 1 : -1];

typedef struct {
    uint32_t build_vram_segments;
    uint32_t try_fuse_tail_read;
    uint32_t allow_dag_schedule;
    uint32_t allow_peer_bar1_fuse;
} gcl_rs_graph_inst_out;
typedef char gcl_rs_graph_inst_out_size_check[(sizeof(gcl_rs_graph_inst_out) == 16) ? 1 : -1];

typedef struct {
    uint32_t n_actions;
    uint32_t seg_handle;
    uint64_t seg_start_qmd_va;
    uint64_t seg_dag_push_va;
    uint32_t seg_dag_push_words;
    uint32_t um_push_bytes;
    uint32_t flags;
    uint32_t pad;
} gcl_rs_graph_lp_in;
typedef char gcl_rs_graph_lp_in_size_check[(sizeof(gcl_rs_graph_lp_in) == 40) ? 1 : -1];

typedef struct {
    uint32_t path;
    uint32_t is_um_dag;
    uint32_t gr_ring_cap;
    uint32_t gr_ring_pg;
    uint32_t max_k9;
    uint32_t pad;
} gcl_rs_graph_lp_out;
typedef char gcl_rs_graph_lp_out_size_check[(sizeof(gcl_rs_graph_lp_out) == 24) ? 1 : -1];

typedef struct {
    uint32_t status;
    uint32_t sorted_count;
    uint32_t num_levels;
    uint32_t edge_count;
} gcl_rs_graph_topo_res;
typedef char gcl_rs_graph_topo_res_size_check[(sizeof(gcl_rs_graph_topo_res) == 16) ? 1 : -1];

typedef struct {
    uint8_t  kind;
    uint8_t  disabled;
    uint8_t  stream_idx;
    uint8_t  dev_idx;
    uint32_t seg_handle;
} gcl_rs_graph_node_meta;
typedef char gcl_rs_graph_node_meta_size_check[(sizeof(gcl_rs_graph_node_meta) == 8) ? 1 : -1];

typedef struct {
    uint32_t run_len;
    uint32_t exec_mode;
    uint32_t async_tail;
    uint32_t action_class;
    uint32_t stop_reason;
    uint32_t pad;
} gcl_rs_graph_replay_plan;
typedef char gcl_rs_graph_replay_plan_size_check[(sizeof(gcl_rs_graph_replay_plan) == 24) ? 1 : -1];

extern int32_t gcl_cuda_rs_graph_plan_instantiate(const gcl_rs_graph_inst_in *inp, gcl_rs_graph_inst_out *out);
extern int32_t gcl_cuda_rs_graph_plan_launch_path(const gcl_rs_graph_lp_in *inp, gcl_rs_graph_lp_out *out);
extern int32_t gcl_cuda_rs_graph_topo_sort(uint32_t node_count, const uint32_t *edges, size_t edge_count, uint32_t *out_order, size_t order_cap, uint32_t *out_levels, size_t levels_cap, gcl_rs_graph_topo_res *out_res);
extern int32_t gcl_cuda_rs_graph_plan_replay_run(const gcl_rs_graph_node_meta *window, size_t window_len, uint32_t window_off, uint32_t total_count, uint32_t max_batch, int32_t respect_stream_boundary, gcl_rs_graph_replay_plan *out);
extern int32_t gcl_cuda_rs_graph_plan_replay_run_ex(const gcl_rs_graph_node_meta *window, size_t window_len, uint32_t window_off, uint32_t total_count, uint32_t max_batch, uint32_t flags, gcl_rs_graph_replay_plan *out);

/* graph_store FFI: aux-node ownership lifecycle, slot allocation & clone flag propagation */
#define GCL_RS_AUX_REL_NONE        0U
#define GCL_RS_AUX_REL_FREE_SRC    1U
#define GCL_RS_AUX_REL_COND_DECREF 2U
#define GCL_RS_AUX_REL_CHILD_GRAPH 3U

#define GCL_RS_AUX_CLONE_BORROW        0U
#define GCL_RS_AUX_CLONE_DEEP_COPY_SRC 1U
#define GCL_RS_AUX_CLONE_COND_INCREF   2U
#define GCL_RS_AUX_CLONE_CHILD_GRAPH   3U

typedef struct {
    uint32_t action;
    uint8_t  clear_src;
    uint8_t  clear_dst;
    uint8_t  destroy_src_exec;
    uint8_t  destroy_dst_graph;
    uint8_t  new_flags;
    uint8_t  _pad[7];
} gcl_rs_graph_aux_release_plan;
typedef char gcl_rs_graph_aux_release_plan_size_check[(sizeof(gcl_rs_graph_aux_release_plan) == 16) ? 1 : -1];

typedef struct {
    int32_t  ok;
    uint32_t slot_idx;
    uint32_t new_count;
    int32_t  err_code;
} gcl_rs_graph_slot_alloc_plan;
typedef char gcl_rs_graph_slot_alloc_plan_size_check[(sizeof(gcl_rs_graph_slot_alloc_plan) == 16) ? 1 : -1];

typedef struct {
    uint32_t action;
    uint8_t  new_flags;
    uint8_t  zero_dst_src;
    uint8_t  clone_dst_graph;
    uint8_t  overflow;
    uint64_t copy_bytes;
    uint64_t _pad;
} gcl_rs_graph_aux_clone_plan;
typedef char gcl_rs_graph_aux_clone_plan_size_check[(sizeof(gcl_rs_graph_aux_clone_plan) == 24) ? 1 : -1];

extern int32_t gcl_cuda_rs_graph_aux_release_plan(uint8_t kind, uint8_t flags, uint64_t src, uint64_t dst, gcl_rs_graph_aux_release_plan *out);
extern int32_t gcl_cuda_rs_graph_alloc_slot_plan(int32_t has_graph, uint32_t current_count, uint32_t max_nodes, gcl_rs_graph_slot_alloc_plan *out);
extern int32_t gcl_cuda_rs_graph_clone_aux_flags(uint8_t kind, uint8_t src_flags, uint64_t src, uint64_t dst, uint64_t len, uint32_t w, uint32_t h, gcl_rs_graph_aux_clone_plan *out);

#define GCL_RS_GRAPH_UPDATE_SUCCESS           0U
#define GCL_RS_GRAPH_UPDATE_ERROR             1U
#define GCL_RS_GRAPH_UPDATE_TOPOLOGY_CHANGED  2U
#define GCL_RS_GRAPH_UPDATE_NODE_TYPE_CHANGED 3U

#define GCL_RS_CAP_OP_BEGIN 0U
#define GCL_RS_CAP_OP_END   1U
#define GCL_RS_CAP_OP_QUERY 2U

typedef struct {
    uint32_t old_node_count;
    uint32_t new_node_count;
    uint32_t old_edge_count;
    uint32_t new_edge_count;
    uint32_t aux_stride;
    uint32_t aux_kind_off;
    uint32_t aux_orig_kind_off;
    uint32_t _pad;
    const uint32_t *old_edges;
    const uint32_t *new_edges;
    const uint8_t  *old_aux;
    const uint8_t  *new_aux;
    const uint8_t  *old_node_stream;
    const uint8_t  *new_node_stream;
    const int32_t  *old_node_max_xdep;
    const int32_t  *new_node_max_xdep;
} gcl_rs_graph_exec_update_in;

typedef struct {
    uint32_t update_result;
    int32_t  cuda_rc;
    uint32_t error_node_idx;
    uint32_t kernel_node_count;
    uint32_t aux_node_count;
    uint8_t  fast_patch_eligible;
    uint8_t  needs_reinstantiate;
    uint8_t  _pad[2];
} gcl_rs_graph_exec_update_plan;
typedef char gcl_rs_graph_exec_update_plan_size_check[(sizeof(gcl_rs_graph_exec_update_plan) == 24) ? 1 : -1];

typedef struct {
    int32_t  cuda_rc;
    uint32_t next_state;
    uint32_t capture_status;
    int32_t  effective_mode;
} gcl_rs_graph_capture_mode_plan;
typedef char gcl_rs_graph_capture_mode_plan_size_check[(sizeof(gcl_rs_graph_capture_mode_plan) == 16) ? 1 : -1];

extern int32_t gcl_cuda_rs_graph_exec_update_plan(const gcl_rs_graph_exec_update_in *inp, gcl_rs_graph_exec_update_plan *out);
extern int32_t gcl_cuda_rs_graph_validate_capture_mode(uint32_t op, uint32_t cur_state, int32_t mode, int32_t stream_matches_origin, int32_t stream_is_captured, int32_t has_graph_arg, gcl_rs_graph_capture_mode_plan *out);

/* vram_cache FFI */
#define GCL_VRAM_CACHE_MAX_ENTRY_BYTES (16ULL << 20)
extern uint8_t  gcl_cuda_rs_vram_cache_try_pop(uint32_t dev_idx, uint64_t min_size, uint64_t max_size, uint32_t *out_buf_id, uint64_t *out_va, uint64_t *out_size);
extern uint8_t  gcl_cuda_rs_vram_cache_try_pop_pa(uint32_t dev_idx, uint64_t min_size, uint64_t max_size, uint32_t *out_buf_id, uint64_t *out_va, uint64_t *out_vram_pa, uint64_t *out_size);
extern uint8_t  gcl_cuda_rs_vram_cache_try_push(uint32_t dev_idx, uint32_t buf_id, uint64_t va, uint64_t size);
extern uint8_t  gcl_cuda_rs_vram_cache_try_push_pa(uint32_t dev_idx, uint32_t buf_id, uint64_t va, uint64_t vram_pa, uint64_t size);
extern size_t   gcl_cuda_rs_vram_cache_drain_dev(uint32_t dev_idx, uint32_t *out_buf_ids, size_t cap);
extern uint64_t gcl_cuda_rs_vram_cache_cached_bytes(uint32_t dev_idx);
static size_t   gcl_vram_cache_drain_dev_locked(int dev);
static size_t   gcl_vram_cache_drain_dev(int dev);
static void     gcl_vram_cache_drain_all_detach(int process_terminating);

/* dev_arch Stage 4 FFI */
extern uint64_t gcl_cuda_rs_mem_info_headroom(uint64_t total_vram_bytes);
extern int32_t  gcl_cuda_rs_copy_sass_supported(uint32_t boot0);
extern uint32_t gcl_cuda_rs_code_arena_chunks(uint64_t total_vram_bytes);

/* export_tbl Stage 5 FFI */
#define GCL_RS_ET_UNKNOWN 0U
#define GCL_RS_ET_D408    1U
#define GCL_RS_ET_6BD5    2U
#define GCL_RS_ET_A094    3U
#define GCL_RS_ET_C693    4U
#define GCL_RS_ET_DD9E    5U
#define GCL_RS_ET_42D8    6U
#define GCL_RS_ET_2131    7U
#define GCL_RS_ET_DA91    8U
#define GCL_RS_ET_6E16    9U
extern uint32_t gcl_cuda_rs_export_table_lookup(const uint8_t *uuid);
extern uint32_t gcl_cuda_rs_cb_align(uint32_t raw_size);

/* vmm_pool Stage 5 FFI */
extern uint64_t gcl_cuda_rs_vmm_granularity(uint32_t option);
extern int32_t  gcl_cuda_rs_vmm_validate_reserve(uint64_t size, uint64_t alignment, uint64_t addr, uint64_t flags);
extern int32_t  gcl_cuda_rs_vmm_validate_map(uint64_t ptr, uint64_t size, uint64_t offset, uint64_t handle_size, uint64_t res_base, uint64_t res_size);
extern int32_t  gcl_cuda_rs_vmm_validate_unmap(uint64_t ptr, uint64_t size, uint64_t res_base, uint64_t res_size);
static int g_w32_enabled = -1;
static inline int gcl_w32_on(void) {
    if (g_w32_enabled < 0) {
        const char *no = getenv("GCL6_NO_W32");
        g_w32_enabled = (no && no[0] && no[0] != '0') ? 0 : 1;
    }
    return g_w32_enabled;
}

enum {
    QP_SYNC_OTHER = 0,
    QP_SYNC_STREAM = 1,
    QP_SYNC_CTX = 2,
    QP_SYNC_DTOH = 3,
    QP_SYNC_HTOD = 4,
    QP_SYNC_EVENT = 5,
    QP_SYNC_GRAPH_TAIL = 6,
    QP_SYNC_GRAPH_H2D = 7,
    QP_SYNC_BUCKETS = 8
};
static int g_qp_init = -1;
static LARGE_INTEGER g_qp_freq = { 0 };
static volatile LONG64 g_qp_gl_cnt = 0, g_qp_gl_ticks = 0, g_qp_gl_um_lin = 0, g_qp_gl_um_dag = 0, g_qp_gl_ioctl = 0;
static volatile LONG64 g_qp_gl_upd_cnt = 0, g_qp_gl_upd_ticks = 0, g_qp_gl_aux_cnt = 0, g_qp_gl_aux_ticks = 0;
static volatile LONG64 g_qp_gl_aux_kind[20] = {0};
static volatile LONG64 g_qp_gl_tail_cnt = 0, g_qp_gl_tail_ticks = 0, g_qp_gl_nodes = 0;
static volatile LONG64 g_qp_sync_cnt = 0, g_qp_sync_ticks = 0, g_qp_sync_um = 0, g_qp_sync_ioctl = 0;
static volatile LONG64 g_qp_sync_bcnt[QP_SYNC_BUCKETS] = {0}, g_qp_sync_bticks[QP_SYNC_BUCKETS] = {0};
static volatile LONG64 g_qp_h2d_cnt = 0, g_qp_h2d_bytes = 0, g_qp_h2d_ticks = 0;
static volatile LONG64 g_qp_h2da_cnt = 0, g_qp_h2da_bytes = 0, g_qp_h2da_ticks = 0;
static volatile LONG64 g_qp_h2d_p_w32 = 0, g_qp_h2d_p_ce2ring = 0, g_qp_h2d_p_ce2uva = 0, g_qp_h2d_p_stage = 0, g_qp_h2d_p_mdl = 0, g_qp_h2d_p_batch = 0;
static volatile LONG64 g_qp_d2h_cnt = 0, g_qp_d2h_bytes = 0, g_qp_d2h_ticks = 0;
static volatile LONG64 g_qp_d2ha_cnt = 0, g_qp_d2ha_bytes = 0, g_qp_d2ha_ticks = 0;
static volatile LONG64 g_qp_lk_cnt = 0, g_qp_lk_ticks = 0, g_qp_fb_cnt = 0, g_qp_fb_ticks = 0;
static volatile LONG64 g_qp_apw_cnt = 0, g_qp_apw_max = 0, g_qp_apw_hr_milli = 0;
static volatile LONG64 g_qp_l2p_cnt = 0, g_qp_l2p_max = 0;
static volatile LONG64 g_qp_carve_cnt = 0, g_qp_ccfg_cnt = 0;
static __declspec(thread) int g_qp_gl_depth = 0;
static __declspec(thread) int g_qp_sync_bkt = 0;

static void gcl_qpc_prof_dump(void) {
    double f = (g_qp_freq.QuadPart > 0) ? (double)g_qp_freq.QuadPart : 10000000.0;
    double to_ms = 1000.0 / f;
    double to_us = 1000000.0 / f;
    static const char *bnames[QP_SYNC_BUCKETS] = { "other","stream","ctx","dtoh","htod","event","gr_tail","gr_h2d" };
    FILE *_qf = fopen("E:\\Temp\\qpc_prof.log", "a"); FILE *_out = _qf ? _qf : stderr; fprintf(_out, "\n[QPC-PROF pid=%lu] w32=%d freq=%.0f Hz\n", (unsigned long)GetCurrentProcessId(), gcl_w32_on(), f);
    fprintf(_out, "  cuGraphLaunch: cnt=%lld nodes=%lld cpu=%.3fms (%.1fus/call) um_lin=%lld um_dag=%lld ioctl=%lld\n",
            g_qp_gl_cnt, g_qp_gl_nodes, g_qp_gl_ticks * to_ms,
            g_qp_gl_cnt ? (g_qp_gl_ticks * to_us / g_qp_gl_cnt) : 0.0,
            g_qp_gl_um_lin, g_qp_gl_um_dag, g_qp_gl_ioctl);
    fprintf(_out, "    upd: cnt=%lld %.3fms | aux: cnt=%lld %.3fms | tail: cnt=%lld %.3fms\n",
            g_qp_gl_upd_cnt, g_qp_gl_upd_ticks * to_ms,
            g_qp_gl_aux_cnt, g_qp_gl_aux_ticks * to_ms,
            g_qp_gl_tail_cnt, g_qp_gl_tail_ticks * to_ms);
    if (g_qp_gl_aux_cnt) {
        fprintf(_out, "    aux_kinds:");
        for (int k = 0; k < 20; k++) {
            if (g_qp_gl_aux_kind[k]) fprintf(_out, " k%d=%lld", k, g_qp_gl_aux_kind[k]);
        }
        fprintf(_out, "\n");
    }
    fprintf(_out, "  sync_dev_hw: cnt=%lld total=%.3fms (%.1fus/call) um_spin=%lld ioctl=%lld\n",
            g_qp_sync_cnt, g_qp_sync_ticks * to_ms,
            g_qp_sync_cnt ? (g_qp_sync_ticks * to_us / g_qp_sync_cnt) : 0.0,
            g_qp_sync_um, g_qp_sync_ioctl);
    fprintf(_out, "    sync_buckets:");
    for (int i = 0; i < QP_SYNC_BUCKETS; i++) {
        if (g_qp_sync_bcnt[i])
            fprintf(_out, " %s=%lld(%.2fms)", bnames[i], g_qp_sync_bcnt[i], g_qp_sync_bticks[i] * to_ms);
    }
    fprintf(_out, "\n");
    fprintf(_out, "  HtoD:  cnt=%lld bytes=%lld total=%.3fms (%.1fus/call) | HtoDA: cnt=%lld bytes=%lld total=%.3fms (%.1fus/call)\n",
            g_qp_h2d_cnt, g_qp_h2d_bytes, g_qp_h2d_ticks * to_ms,
            g_qp_h2d_cnt ? (g_qp_h2d_ticks * to_us / g_qp_h2d_cnt) : 0.0,
            g_qp_h2da_cnt, g_qp_h2da_bytes, g_qp_h2da_ticks * to_ms,
            g_qp_h2da_cnt ? (g_qp_h2da_ticks * to_us / g_qp_h2da_cnt) : 0.0);
    fprintf(_out, "    h2d_paths: w32=%lld ce2_ring=%lld ce2_uva=%lld stage=%lld mdl=%lld batch=%lld\n",
            g_qp_h2d_p_w32, g_qp_h2d_p_ce2ring, g_qp_h2d_p_ce2uva, g_qp_h2d_p_stage, g_qp_h2d_p_mdl, g_qp_h2d_p_batch);
    fprintf(_out, "  DtoH:  cnt=%lld bytes=%lld total=%.3fms (%.1fus/call) | DtoHA: cnt=%lld bytes=%lld total=%.3fms (%.1fus/call)\n",
            g_qp_d2h_cnt, g_qp_d2h_bytes, g_qp_d2h_ticks * to_ms,
            g_qp_d2h_cnt ? (g_qp_d2h_ticks * to_us / g_qp_d2h_cnt) : 0.0,
            g_qp_d2ha_cnt, g_qp_d2ha_bytes, g_qp_d2ha_ticks * to_ms,
            g_qp_d2ha_cnt ? (g_qp_d2ha_ticks * to_us / g_qp_d2ha_cnt) : 0.0);
    fprintf(_out, "  LaunchKernel: cnt=%lld total=%.3fms (%.1fus/call) | flush_batch: cnt=%lld total=%.3fms (%.1fus/call)\n",
            g_qp_lk_cnt, g_qp_lk_ticks * to_ms,
            g_qp_lk_cnt ? (g_qp_lk_ticks * to_us / g_qp_lk_cnt) : 0.0,
            g_qp_fb_cnt, g_qp_fb_ticks * to_ms,
            g_qp_fb_cnt ? (g_qp_fb_ticks * to_us / g_qp_fb_cnt) : 0.0);
    fprintf(_out, "  features: apw_cnt=%lld(max=%lld,hr=%.3f) l2persist_cnt=%lld(max=%lld) carveout_cnt=%lld cachecfg_cnt=%lld\n",
            g_qp_apw_cnt, g_qp_apw_max, (double)g_qp_apw_hr_milli / 1000.0,
            g_qp_l2p_cnt, g_qp_l2p_max, g_qp_carve_cnt, g_qp_ccfg_cnt);
    fflush(_out); if (_qf) fclose(_qf);
}

static inline int qpc_prof_on(void) {
    if (g_qp_init < 0) {
        const char *ev = getenv("GCL6_QPC_PROF");
        if (ev && ev[0] && ev[0] != '0') {
            QueryPerformanceFrequency(&g_qp_freq);
            g_qp_init = 1;
            atexit(gcl_qpc_prof_dump);
        } else {
            g_qp_init = 0;
        }
    }
    return g_qp_init;
}
static inline LONG64 qp_now(void) {
    LARGE_INTEGER li;
    QueryPerformanceCounter(&li);
    return (LONG64)li.QuadPart;
}

static gcl_drv_buf *g_last_buf = NULL;
static gcl_drv_dev g_devs[GCL_MAX_DEVS];
static int g_ndevs = 0;
static CRITICAL_SECTION *gcl_handle_um_cs(HANDLE h) {
    for (int i = 0; i < g_ndevs; i++) {
        if (g_devs[i].h == h && g_devs[i].um_cs_init) return &g_devs[i].um_cs;
    }
    return g_cs_init ? &g_um_cs : NULL;
}
static __declspec(thread) int g_cur_dev = 0;
static __declspec(thread) int g_ctx_stack[64];
static __declspec(thread) int g_ctx_sp = 0;
static gcl_drv_buf g_bufs[GCL_MAX_BUFS];
static volatile int g_buf_hwm = 0;
static inline void gcl_buf_note_slot(int idx) { int h = g_buf_hwm; if (idx + 1 > h) g_buf_hwm = idx + 1; }

static int nlog_enabled(void) {
    if (g_nvcuda_log < 0) {
        const char *v = getenv("GCL6_NVCUDA_LOG");
        g_nvcuda_log = (v && v[0] && v[0] != '0') ? 1 : 0;
    }
    return g_nvcuda_log;
}
#define NLOG(...) do { if (nlog_enabled()) { fprintf(stderr, __VA_ARGS__); fflush(stderr); } } while (0)
static int g_after_glob = 0;
#define ALOG(...) do { if (g_after_glob && nlog_enabled()) { fprintf(stderr, __VA_ARGS__); fflush(stderr); } } while (0)

static void gcl_nvcuda_redir_log(const char *fmt, ...) {
    const char *path = getenv("GCL6_REDIR_LOG_FILE");
    if (!path || !path[0]) return;
    FILE *fp = fopen(path, "a");
    if (!fp) return;
    fprintf(fp, "[nvcuda pid=%lu] ", (unsigned long)GetCurrentProcessId());
    va_list ap;
    va_start(ap, fmt);
    vfprintf(fp, fmt, ap);
    va_end(ap);
    fputc('\n', fp);
    fclose(fp);
}

static uint32_t gcl_um_smem_cfg_for_bytes(uint32_t bytes) { return gcl_cuda_rs_qmd_smem_cfg_for_bytes(bytes); }

static uint32_t gcl_pack_launch_regs(const gcl_rs_func_info *fi, uint32_t smem_bytes) {
    int dev = (fi->dev >= 0 && fi->dev < g_ndevs) ? fi->dev : 0;
    uint32_t max_smem = (g_devs[dev].max_smem_per_sm > 0) ? (uint32_t)g_devs[dev].max_smem_per_sm : 102400U;
    return gcl_cuda_rs_qmd_pack_launch_regs(fi->regs, fi->barriers, fi->smem_carveout, max_smem, smem_bytes);
}

static uint32_t gcl_um_calc_smem_target_cfg(const gcl_drv_dev *dc, uint32_t max_smem, uint32_t smem_aligned, uint32_t regs, uint32_t bx, uint32_t by, uint32_t bz, uint32_t carve_hint) {
    (void)max_smem;
    return gcl_cuda_rs_qmd_calc_smem_target_cfg(dc->boot0, smem_aligned, regs, bx, by, bz, carve_hint);
}

static __declspec(thread) int g_in_w32_fb = 0;
DLLEXPORT CUresult cuMemcpyHtoD_v2(CUdeviceptr dstDevice, const void *srcHost, size_t ByteCount);
DLLEXPORT CUresult cuMemcpyDtoH_v2(void *dstHost, CUdeviceptr srcDevice, size_t ByteCount);
static CUresult flush_dev_d2d_q(int dev) {
    if (dev < 0 || dev >= g_ndevs) return CUDA_SUCCESS;
    gcl_drv_dev *dc = &g_devs[dev];
    int use_dev_cs = dc->dev_cs_init;
    if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
    uint32_t cnt = dc->d2d_q_cnt;
    if (!cnt) {
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return CUDA_SUCCESS;
    }
    if (cnt > 512U) cnt = 512U;
    uint32_t bid = dc->d2d_q_bid ? dc->d2d_q_bid : 1U;
    dc->d2d_q_cnt = 0U;
    GCL6_VRAM_XFER xf = { GCL6_MAGIC, bid, 9U, 0ULL, (uint64_t)cnt, (uint64_t)(uintptr_t)dc->d2d_q, 0ULL };
    DWORD ret = 0;
    if (gcl_ioctl(dc->h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL) && xf.rep == (uint64_t)cnt) {
        dc->hw_pending = 0;
        dc->pending_tag = 0;
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return CUDA_SUCCESS;
    }
    struct { uint64_t src_va, dst_va; uint32_t len, pad; } local_q[512];
    memcpy(local_q, dc->d2d_q, (size_t)cnt * sizeof(local_q[0]));
    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
    /* Fallback to direct byte-exact sync copy if driver doesn't support 9U */
    for (uint32_t i = 0; i < cnt; i++) {
        uint8_t stg[4096];
        size_t done = 0, tot = local_q[i].len;
        while (done < tot) {
            size_t ch = ((tot - done) > sizeof(stg)) ? sizeof(stg) : (tot - done);
            CUresult r1 = cuMemcpyDtoH_v2(stg, (CUdeviceptr)(local_q[i].src_va + done), ch);
            if (r1 != CUDA_SUCCESS) return r1;
            CUresult r2 = cuMemcpyHtoD_v2((CUdeviceptr)(local_q[i].dst_va + done), stg, ch);
            if (r2 != CUDA_SUCCESS) return r2;
            done += ch;
        }
    }
    return CUDA_SUCCESS;
}

/* Stage one GPFIFO entry via Rust plan_gpfifo_publish without ringing the doorbell.
 * Caller MUST hold per-device um_cs. */
static inline int gcl_um_stage_gpfifo_entry_locked(gcl_drv_dev *dc, uint32_t *io_gp_put, uint64_t pb_va, uint32_t pb_words) {
    gcl_rs_gpfifo_publish_in pin = { pb_va, pb_words, *io_gp_put, 512U, 0U };
    gcl_rs_gpfifo_publish_out pout = { 0 };
    if (!gcl_cuda_rs_um_gpfifo_publish(&pin, &pout)) return 0;
    uint64_t *ring = (uint64_t *)(uintptr_t)dc->um.ring_va;
    ring[pout.slot_idx] = pout.entry;
    *io_gp_put = pout.next_gp_put;
    return 1;
}

/* Publish updated GP_PUT to um_state[1], USERD GP_PUT, and ring the GPU doorbell.
 * Caller MUST hold per-device um_cs. */
static inline void gcl_um_ring_doorbell_locked(gcl_drv_dev *dc, uint32_t next_gp_put) {
    volatile uint32_t *um_state = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
    volatile uint32_t *gp_put = (volatile uint32_t *)(uintptr_t)(dc->um.userd_va + dc->um.gp_put_off);
    volatile uint32_t *doorbell = (volatile uint32_t *)(uintptr_t)(dc->um.doorbell_va + dc->um.doorbell_off);
    um_state[1] = next_gp_put;
    MemoryBarrier();
    um_state[2] = 1U;
    *gp_put = next_gp_put;
    _mm_sfence();
    *doorbell = dc->um.runlist << 16;
}

/* Unified single-entry UM GPFIFO publish + doorbell ring.
 * Caller MUST hold per-device um_cs and have written um_state metadata before calling. */
static inline void gcl_um_submit_gpfifo_entry_locked(gcl_drv_dev *dc, uint64_t pb_va, uint32_t pb_words) {
    volatile uint32_t *um_state = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
    uint32_t cur_gp_put = um_state[1];
    if (gcl_um_stage_gpfifo_entry_locked(dc, &cur_gp_put, pb_va, pb_words)) {
        gcl_um_ring_doorbell_locked(dc, cur_gp_put);
    }
}

static volatile LONG64 g_w32_calls[8] = {0}, g_w32_items = 0, g_w32_flushes = 0, g_w32_fb = 0;
static CUresult flush_dev_w32_why(int dev, int why) {
    if (dev < 0 || dev >= g_ndevs) return CUDA_SUCCESS;
    gcl_drv_dev *dc = &g_devs[dev];
    int use_dev_cs = dc->dev_cs_init;
    if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
    uint32_t cnt = dc->w32_cnt;
    if (!cnt) {
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return CUDA_SUCCESS;
    }
    if (cnt > 128U) cnt = 128U;
    if (gcl_env_flags() & GCL_ENV_W32_PROF) {
        InterlockedIncrement64(&g_w32_calls[why & 7]);
        InterlockedAdd64(&g_w32_items, (LONG64)cnt);
        LONG64 fl = InterlockedIncrement64(&g_w32_flushes);
        if ((fl % 10000LL) == 1LL) {
            fprintf(stderr, "[w32prof] fl=%lld items=%lld fb=%lld why=(fdb=%lld sdh=%lld h4=%lld hs=%lld d2h=%lld a4=%lld lk=%lld gl=%lld)\n",
                    fl, g_w32_items, g_w32_fb,
                    g_w32_calls[0], g_w32_calls[1], g_w32_calls[2], g_w32_calls[3],
                    g_w32_calls[4], g_w32_calls[5], g_w32_calls[6], g_w32_calls[7]);
            fflush(stderr);
        }
    }
    dc->w32_cnt = 0U;
    static uint32_t g_w32_flags = 0U;
    static int g_w32_init = 0;
    if (!g_w32_init) {
        const char *fev = getenv("GCL6_W32_FLAGS");
        g_w32_flags = fev ? (uint32_t)strtoul(fev, NULL, 0) : 0x00000001U;
        g_w32_init = 1;
    }
    if (!(gcl_env_flags() & GCL_ENV_NO_UM_GPFIFO) && dc->um_ready && dc->um.push_va != 0ULL && dc->um.push_bytes >= 8192U && cnt <= 128U) {
        /* Any regular IOCTL can republish PUT, bank tags and CE state.
         * Serialize its snapshot with UM through doorbell publication.
         * Lock order: dev_cs, then per-device um_cs. */
        CRITICAL_SECTION *ucs = gcl_dev_um_cs(dc);
        if (ucs) EnterCriticalSection(ucs);
        volatile uint32_t *um_state = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
        if (um_state[3] == dc->um.userd_sel && (um_state[4] & 1U) == 0U) {
            volatile uint32_t *sem = (volatile uint32_t *)(uintptr_t)dc->um.sem_va;
            uint32_t bank = um_state[5] & 1U;
            uint32_t next_bank = bank ^ 1U;
            uint32_t wait_tag = um_state[6U + bank];
            int bank_ok = 1;
            if (wait_tag) {
                bank_ok = gcl_um_spin_wait_sem(sem, wait_tag, 3000ULL);
            }
            if (bank_ok) {
                uint32_t tag = um_state[0] + 1U;
                const uint64_t va_sem = 0x8040400000ULL + 12ULL * 4096ULL;
                if (!tag) { tag = 1U; *sem = 0U; }
                uint32_t *push = (uint32_t *)((uint8_t *)(uintptr_t)dc->um.push_va + (size_t)bank * 4096U);
                uint32_t nw = 0U;
                {
                    uint32_t ce2_pend = um_state[17];
                    uint32_t ce2_synced = um_state[18];
                    if (ce2_pend != 0U && (int32_t)(ce2_pend - ce2_synced) > 0) {
                        volatile uint32_t *ce2_sem = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x380);
                        if ((int32_t)(*ce2_sem - ce2_pend) < 0) {
                            uint64_t va_ce2_sem = va_sem + 0x380ULL;
                            push[nw++] = (1U << 29) | (5U << 16) | (0U << 13) | (0x5cU >> 2);
                            push[nw++] = (uint32_t)va_ce2_sem;
                            push[nw++] = (uint32_t)(va_ce2_sem >> 32) & 0xFFU;
                            push[nw++] = ce2_pend;
                            push[nw++] = 0U;
                            push[nw++] = 0x00001003U;
                        }
                        um_state[18] = ce2_pend;
                    }
                }
                nw += (uint32_t)gcl_cuda_rs_pb_emit_w32_batch(
                    push + nw, 1024U - nw, dc->w32_va, dc->w32_val, cnt, g_w32_flags, va_sem, tag);
                uint64_t va_push = 0x8040400000ULL + (208ULL + (uint64_t)bank) * 4096ULL;
                um_state[0] = tag;
                InterlockedOr((volatile LONG *)&um_state[4], 2); /* Ensure next GR0 kernel sees HOST-written L2/VRAM updates */
                um_state[5] = next_bank;
                um_state[6U + bank] = tag;
                um_state[8] = tag;
                um_state[31] = 1U;
                gcl_um_submit_gpfifo_entry_locked(dc, va_push, nw);
                dc->hw_pending = 1;
                dc->pending_tag = tag;
                if (ucs) LeaveCriticalSection(ucs);
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                return CUDA_SUCCESS;
            }
        }
        if (ucs) LeaveCriticalSection(ucs);
    }
    uint64_t local_va[128];
    uint32_t local_val[128];
    memcpy(local_va, dc->w32_va, (size_t)cnt * sizeof(local_va[0]));
    memcpy(local_val, dc->w32_val, (size_t)cnt * sizeof(local_val[0]));
    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
    /* Fallback: slow sync H2D (guarded against recursion) */
    InterlockedIncrement64(&g_w32_fb);
    g_in_w32_fb = 1;
    for (uint32_t i = 0; i < cnt; i++) {
        CUresult r = cuMemcpyHtoD_v2((CUdeviceptr)local_va[i], &local_val[i], 4);
        if (r != CUDA_SUCCESS) { g_in_w32_fb = 0; return r; }
    }
    g_in_w32_fb = 0;
    return CUDA_SUCCESS;
}

static void dump_hang_diag(HANDLE h, const char *tag);
static const char *gcl_lookup_prog_name(int dev, uint32_t pid);
typedef struct gcl_hist_item_t {
    uint32_t pid, g[3], b[3], regs, sh, lmem, pb;
} gcl_hist_item_t;
typedef struct gcl_hist_batch_t {
    uint32_t tag, n;
    gcl_hist_item_t it[32];
} gcl_hist_batch_t;
static gcl_hist_batch_t g_hist_batch[4];
static uint32_t g_hist_idx = 0U;

static CUresult flush_dev_batch_impl(int dev);

static CUresult sync_dev_hw(int dev);

/* Extended 1024-slot UM CB0/QMD + 256-slot Pushbuf Ring in Pinned UVA (8,716,288 B):
 *   +0x000000: CB0[1024]     (stride 8192)
 *   +0x800000: QMD[1024]     (stride 256, 256B-aligned for va >> 8)
 *   +0x840000: Pushbuf[256]  (stride 256)
 * Must be called WITHOUT dev_cs or um_cs held (gcl_pin_uva_on_dev acquires g_cs). */
static int gcl_ensure_um_ext_ring(int dev) {
    if (dev < 0 || dev >= g_ndevs) return 0;
    gcl_drv_dev *dc = &g_devs[dev];
    if (dc->um_ext_cpu) return 1;
    if (dc->um_ext_tried) return 0;
    if (getenv("GCL6_NO_EXT_UM_RING")) {
        InterlockedExchange((volatile LONG *)&dc->um_ext_tried, 1);
        return 0;
    }
    if (InterlockedCompareExchange((volatile LONG *)&dc->um_ext_tried, 1, 0) != 0) {
        return dc->um_ext_cpu != NULL;
    }
    const size_t total_sz = 1024U * 8192U + 1024U * 256U + 256U * 256U; /* 8,716,288 bytes */
    void *mem = _aligned_malloc(total_sz, 4096U);
    if (!mem) return 0;
    memset(mem, 0, total_sz);
    if (gcl_pin_uva_on_dev(dev, mem, total_sz, 0U) != CUDA_SUCCESS) {
        _aligned_free(mem);
        return 0;
    }
    uint64_t va = find_uva_va(mem, total_sz, dev);
    if (!va) {
        _aligned_free(mem);
        return 0;
    }
    /* Clear TLB dirty flag immediately so the next UM GPFIFO batch can use the UVA ring. */
    (void)drv_req(dc->h, GCL6_OP_SYNC, 0, 0, NULL, 0, NULL, NULL);
    dc->um_ext_va = va;
    MemoryBarrier();
    dc->um_ext_cpu = (uint8_t *)mem;
    NLOG("[nvcuda] dev%d ext UM ring pinned: 1024 slots + 256 push @ 0x%llx (%zu KiB)\n",
         dev, (unsigned long long)va, total_sz >> 10);
    return 1;
}

/* Process-wide shared 4 KiB pinned semaphore page for GPU-side cross-device events.
 * Producer device d owns cache-line-isolated slot at byte offset d * 64 (dwords[d * 16]). */
static volatile uint32_t *g_peer_sem_cpu = NULL;
static uint64_t g_peer_sem_va[GCL_MAX_DEVS];
static volatile LONG g_peer_sem_tried[GCL_MAX_DEVS];

static uint64_t gcl_ensure_peer_sem(int dev) {
    if (dev < 0 || dev >= g_ndevs) return 0ULL;
    if (g_peer_sem_va[dev]) return g_peer_sem_va[dev];
    if (g_peer_sem_tried[dev]) return 0ULL;
    if (getenv("GCL6_NO_PEER_SEM")) {
        InterlockedExchange(&g_peer_sem_tried[dev], 1);
        return 0ULL;
    }
    if (!g_peer_sem_cpu) {
        void *mem = _aligned_malloc(4096U, 4096U);
        if (!mem) return 0ULL;
        memset(mem, 0, 4096U);
        if (InterlockedCompareExchangePointer((PVOID volatile *)&g_peer_sem_cpu, mem, NULL) != NULL) {
            _aligned_free(mem);
        }
    }
    if (InterlockedCompareExchange(&g_peer_sem_tried[dev], 1, 0) != 0) {
        return g_peer_sem_va[dev];
    }
    if (gcl_pin_uva_on_dev(dev, (void *)g_peer_sem_cpu, 4096U, 0U) != CUDA_SUCCESS) {
        return 0ULL;
    }
    uint64_t va = find_uva_va((const void *)g_peer_sem_cpu, 4096U, dev);
    if (!va) return 0ULL;
    (void)drv_req(g_devs[dev].h, GCL6_OP_SYNC, 0, 0, NULL, 0, NULL, NULL);
    g_peer_sem_va[dev] = va;
    NLOG("[nvcuda] dev%d peer_sem pinned @ 0x%llx\n", dev, (unsigned long long)va);
    return va;
}

/* Emit a single GPU-side peer semaphore RELEASE_WFI (0x00100001) or ACQ_CIRC_GEQ_SWITCH (0x00001003)
 * into 1 pushbuf slot of the extended UVA pushbuf ring. Caller MUST hold dev_cs. */
static int gcl_um_emit_peer_sem_locked(int dev, uint64_t peer_va, uint32_t peer_val, uint32_t peer_flags, int mark_data_dirty) {
    if (dev < 0 || dev >= g_ndevs || !peer_va) return 0;
    gcl_drv_dev *dc = &g_devs[dev];
    if (!dc->um_ready || !dc->um_ext_cpu || !dc->um_ext_va ||
        !dc->um.sem_va || !dc->um.ring_va || !dc->um.userd_va || !dc->um.doorbell_va)
        return 0;
    CRITICAL_SECTION *ucs = gcl_dev_um_cs(dc);
    if (ucs) EnterCriticalSection(ucs);
    volatile uint32_t *um_state = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
    if (um_state[3] != dc->um.userd_sel || (um_state[4] & 1U) != 0U) {
        if (ucs) LeaveCriticalSection(ucs);
        return 0;
    }
    volatile uint32_t *sem = (volatile uint32_t *)(uintptr_t)dc->um.sem_va;
    gcl_rs_um_batch_alloc rs_alloc = {0};
    gcl_cuda_rs_ring_prepare_batch_ex(&dc->um_ring, dc->um_epoch, um_state[0], um_state[6], um_state[7],
                                      0U, 0, 1024U, 256U, 0, &rs_alloc);
    uint32_t slot_base = rs_alloc.slot_base;
    uint32_t push_slot = rs_alloc.push_slot;
    uint32_t wait_tag = rs_alloc.wait_tag;
    if (wait_tag) {
        if (!gcl_um_spin_wait_sem(sem, wait_tag, 3000ULL)) {
            if (ucs) LeaveCriticalSection(ucs);
            return 0;
        }
    }
    uint32_t prev_tag = um_state[0];
    gcl_rs_um_tag_step rs_step = {0};
    gcl_cuda_rs_ring_step_tag(&dc->um_ring, prev_tag, um_state[1], &rs_step);
    uint32_t tag = rs_step.tag;
    const uint64_t va_sem = 0x8040400000ULL + 12ULL * 4096ULL;
    if (rs_step.wrapped) *sem = 0U;

    uint32_t *push = (uint32_t *)(dc->um_ext_cpu + 0x840000U + (size_t)push_slot * 256U);
    uint32_t nw = 0U;
    if (peer_flags == 0x00100001U) {
        uint32_t ce2_pend = um_state[17];
        uint32_t ce2_synced = um_state[18];
        if (ce2_pend != 0U && (int32_t)(ce2_pend - ce2_synced) > 0) {
            volatile uint32_t *ce2_sem = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x380);
            if ((int32_t)(*ce2_sem - ce2_pend) < 0) {
                nw += (uint32_t)gcl_cuda_rs_pb_emit_sem_execute(
                    push + nw, 64U - nw, va_sem + 0x380ULL, ce2_pend, 0x00001003U);
            }
            um_state[18] = ce2_pend;
        }
    }
    nw += (uint32_t)gcl_cuda_rs_pb_emit_sem_execute(push + nw, 64U - nw, peer_va, peer_val, peer_flags);
    nw += (uint32_t)gcl_cuda_rs_pb_emit_sem_execute(push + nw, 64U - nw, va_sem, tag, 0x00000001U);

    uint64_t va_push = dc->um_ext_va + 0x840000ULL + (uint64_t)push_slot * 256ULL;

    gcl_rs_um_commit_out rs_commit = {0};
    int32_t dummy_ext = -1;
    gcl_cuda_rs_ring_commit_batch_ex(&dc->um_ring, slot_base, push_slot, 0U, tag, &dummy_ext, 0U, 1024U, 256U, 0, &rs_commit);

    um_state[0] = rs_commit.tag;
    um_state[8] = tag;
    if (peer_flags == 0x00100001U) um_state[31] = 1U;
    if (mark_data_dirty) InterlockedOr((volatile LONG *)&um_state[4], 2);
    gcl_um_submit_gpfifo_entry_locked(dc, va_push, nw);
    dc->hw_pending = 1;
    dc->pending_tag = tag;
    dc->um_dirty = 1;
    if (ucs) LeaveCriticalSection(ucs);
    return 1;
}
static int gcl_ext_cb_alloc_slot(int dev, uint8_t **out_cpu, uint64_t *out_va) {
    gcl_drv_dev *dc = &g_devs[dev];
    if (!dc->ext_cb_cpu) {
        void *mem = _aligned_malloc(64U * 65536U, 4096U);
        if (!mem) return -1;
        memset(mem, 0, 64U * 65536U);
        if (gcl_pin_uva_on_dev(dev, mem, 64U * 65536U, 0U) != CUDA_SUCCESS) {
            _aligned_free(mem);
            return -1;
        }
        dc->ext_cb_cpu = (uint8_t *)mem;
        dc->ext_cb_va = find_uva_va(mem, 64U * 65536U, dev);
        if (!dc->ext_cb_va) return -1;
    }
    uint32_t eslot = 0U, wt = 0U;
    gcl_cuda_rs_ring_alloc_ext_cb(&dc->um_ring, &eslot, &wt);
    if (wt && dc->um_ready && dc->um.sem_va) {
        volatile uint32_t *sem = (volatile uint32_t *)(uintptr_t)dc->um.sem_va;
        uint32_t sp = 0U;
        while ((int32_t)(*sem - wt) < 0) {
            if ((++sp & 1023U) == 0U) {
                if (sp >= 4000000U) { sync_dev_hw(dev); break; }
                _mm_pause();
            }
        }
    }
    *out_cpu = dc->ext_cb_cpu + (size_t)eslot * 65536U;
    *out_va  = dc->ext_cb_va + (uint64_t)eslot * 65536U;
    return (int)eslot;
}

static CUresult flush_dev_batch(int dev) {
    if (!qpc_prof_on()) return flush_dev_batch_impl(dev);
    LONG64 t0 = qp_now();
    CUresult r = flush_dev_batch_impl(dev);
    InterlockedIncrement64(&g_qp_fb_cnt);
    InterlockedAdd64(&g_qp_fb_ticks, qp_now() - t0);
    return r;
}
static CUresult flush_dev_batch_impl(int dev) {
    if (dev < 0 || dev >= g_ndevs) return CUDA_SUCCESS;
    gcl_drv_dev *dc = &g_devs[dev];
    if (!dc->nbatch && !dc->d2d_q_cnt && !dc->w32_cnt) return CUDA_SUCCESS;
    if (!dc->um_ext_tried && dc->um_ready) (void)gcl_ensure_um_ext_ring(dev);
    int use_dev_cs = dc->dev_cs_init;
    if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
    if (dc->d2d_q_cnt) { CUresult dr = flush_dev_d2d_q(dev); if (dr != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return dr; } }
    if (dc->w32_cnt) { CUresult wr = flush_dev_w32_why(dev, 0); if (wr != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return wr; } }
    uint32_t n = dc->nbatch;
    if (!n) {
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return CUDA_SUCCESS;
    }
    dc->nbatch = 0;
    if (InterlockedExchangeAdd(&g_any_batch, -(LONG)n) < (LONG)n) InterlockedExchange(&g_any_batch, 0);
    DWORD ret = 0;
    /* Phase 2: Zero-Syscall Double-Buffered Multi-Kernel Userspace GPFIFO (1..32 kernels).
     * Builds CB0 (param_bytes only), QMDV03_00 with DEPENDENT_QMD0 chain + prefetch, and
     * PushBuf directly in userspace mapped DMA memory, then rings the GPU doorbell with
     * ZERO kernel transitions! Falls back seamlessly to IOCTL_GCL6_LAUNCH_BATCH whenever
     * TLB/Data/LMEM is dirty or any kernel is not resident in CodeArena. */
    static int g_um_stats = -1;
    static volatile LONG64 g_st_um = 0, g_st_fast = 0, g_st_batch = 0, g_st_nocode = 0, g_st_nolm = 0, g_st_bank = 0, g_st_tlb = 0, g_st_n32 = 0, g_st_pb = 0;
    static volatile LONG64 g_st_last_ms = 0;
    if (g_um_stats < 0) g_um_stats = getenv("GCL6_UM_STATS") ? 1 : 0;
    if (g_um_stats) {
        if (n > (GCL_MAX_BATCH / 2U)) InterlockedIncrement64(&g_st_n32);
        else if (dc->um_ready && (((volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100))[4] & 1U)) InterlockedIncrement64(&g_st_tlb);
        ULONGLONG now = GetTickCount64();
        LONG64 prev = g_st_last_ms;
        if (now - (ULONGLONG)prev >= 1000ULL && InterlockedCompareExchange64(&g_st_last_ms, (LONG64)now, prev) == prev) {
            fprintf(stderr, "[umstat] um=%lld fast=%lld batch=%lld n32=%lld tlb=%lld nocode=%lld nolm=%lld pb=%lld bank=%lld\n",
                    g_st_um, g_st_fast, g_st_batch, g_st_n32, g_st_tlb, g_st_nocode, g_st_nolm, g_st_pb, g_st_bank);
            fflush(stderr);
        }
    }
    int no_um_env = (gcl_env_flags() & GCL_ENV_NO_UM_GPFIFO) ? 1 : 0;
    if (!no_um_env && n <= (GCL_MAX_BATCH / 2U) && dc->um_ready &&
        dc->um.push_va != 0ULL && dc->um.push_bytes >= 8192U && dc->um.cb_bytes >= (64U * 8192U) && dc->um.qmd_bytes >= (64U * 4096U)) {
        /* Any regular IOCTL can republish PUT, bank tags and CE state.
         * Serialize its snapshot with UM through doorbell publication.
         * Lock order: dev_cs, then per-device um_cs. */
        CRITICAL_SECTION *ucs = gcl_dev_um_cs(dc);
        if (ucs) EnterCriticalSection(ucs);
        volatile uint32_t *um_state = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
        uint64_t lmem_va = ((uint64_t)um_state[13] << 32) | (uint64_t)um_state[12];
        uint64_t lmem_tpc = ((uint64_t)um_state[15] << 32) | (uint64_t)um_state[14];
        uint32_t lmem_per_thr = um_state[16];
        uint32_t copy_regs = um_state[21];
        uint64_t copy_code_va = ((uint64_t)um_state[23] << 32) | (uint64_t)um_state[22];
        gcl_rs_um_batch_item_meta rs_items[GCL_MAX_BATCH / 2U];
        for (uint32_t s = 0; s < n; s++) {
            rs_items[s].lmem_bytes = dc->batch[s].lmem_bytes;
            rs_items[s].prog_id = dc->batch[s].prog_id;
            rs_items[s].param_bytes = dc->batch[s].param_bytes;
            rs_items[s].pad = 0U;
            rs_items[s].code_va = dc->batch_code_va[s];
            rs_items[s].ext_cb_va = dc->batch_ext_cb_va[s];
        }
        gcl_rs_um_precond rs_pre = {
            (uint32_t)no_um_env, (uint32_t)(dc->um_ready ? 1U : 0U),
            dc->um.push_va, dc->um.push_bytes, dc->um.cb_bytes, dc->um.qmd_bytes,
            dc->um.userd_sel, um_state[3], um_state[4], lmem_per_thr, copy_regs,
            lmem_va, copy_code_va, n, 0U
        };
        gcl_rs_um_eligibility rs_elig = {0};
        gcl_cuda_rs_ring_check_eligible(&rs_pre, rs_items, n, &rs_elig);
        if (!rs_elig.can_um && rs_elig.reject_code == GCL_RS_UM_REJ_TLB_DIRTY && rs_elig.need_ext_sync) {
            if (ucs) LeaveCriticalSection(ucs);
            (void)drv_req(dc->h, GCL6_OP_SYNC, 0, 0, NULL, 0, NULL, NULL);
            if (ucs) EnterCriticalSection(ucs);
            lmem_va = ((uint64_t)um_state[13] << 32) | (uint64_t)um_state[12];
            lmem_tpc = ((uint64_t)um_state[15] << 32) | (uint64_t)um_state[14];
            lmem_per_thr = um_state[16];
            copy_regs = um_state[21];
            copy_code_va = ((uint64_t)um_state[23] << 32) | (uint64_t)um_state[22];
            rs_pre.state_userd_sel = um_state[3];
            rs_pre.state_flags = um_state[4];
            rs_pre.lmem_per_thr = lmem_per_thr;
            rs_pre.copy_regs = copy_regs;
            rs_pre.lmem_va = lmem_va;
            rs_pre.copy_code_va = copy_code_va;
            gcl_cuda_rs_ring_check_eligible(&rs_pre, rs_items, n, &rs_elig);
        }
        if (!rs_elig.can_um) {
            if (g_um_stats) {
                if (rs_elig.reject_code == GCL_RS_UM_REJ_NOCODE) InterlockedIncrement64(&g_st_nocode);
                else if (rs_elig.reject_code == GCL_RS_UM_REJ_NOLM) InterlockedIncrement64(&g_st_nolm);
                else if (rs_elig.reject_code == GCL_RS_UM_REJ_PARAM_B) InterlockedIncrement64(&g_st_pb);
            }
            if (dc->batch_ext_cb_va[0] != 0ULL && rs_elig.reject_code >= GCL_RS_UM_REJ_LMEM_OVF) {
                fprintf(stderr, "[nvcuda] WARN ext-CB0 fell back to kernel! lmem=%u lmem_va=0x%llx lmem_thr=%u code_va=0x%llx\n",
                        dc->batch[0].lmem_bytes, (unsigned long long)lmem_va, lmem_per_thr, (unsigned long long)dc->batch_code_va[0]);
                fflush(stderr);
            }
        } else {
                volatile uint32_t *sem = (volatile uint32_t *)(uintptr_t)dc->um.sem_va;
                int use_ext = (dc->um_ext_cpu != NULL && dc->um_ext_va != 0ULL);
                uint32_t cap_slots = use_ext ? 1024U : 64U;
                uint32_t cap_push = use_ext ? 256U : 32U;
                int32_t shared_kmd_banks = use_ext ? 0 : 1;
                gcl_rs_um_batch_alloc rs_alloc = {0};
                gcl_cuda_rs_ring_prepare_batch_ex(&dc->um_ring, dc->um_epoch, um_state[0], um_state[6], um_state[7],
                                                  n, (dc->batch_ext_cb_va[0] != 0ULL) ? 1 : 0,
                                                  cap_slots, cap_push, shared_kmd_banks, &rs_alloc);
                uint32_t slot_base = rs_alloc.slot_base;
                uint32_t push_slot = rs_alloc.push_slot;
                uint32_t wait_tag = rs_alloc.wait_tag;
                int bank_ok = 1;
                if (wait_tag) {
                    if (!gcl_um_spin_wait_sem(sem, wait_tag, (ULONGLONG)rs_alloc.max_wait_ms)) {
                        if (g_um_stats) InterlockedIncrement64(&g_st_bank);
                        bank_ok = 0;
                    }
                }
                if (bank_ok) {
                    uint32_t ce2_pend = um_state[17];
                    uint32_t ce2_synced = um_state[18];
                    int ce2_need = (ce2_pend != 0U && (int32_t)(ce2_pend - ce2_synced) > 0);
                    int data_dirty = ((um_state[4] & 2U) != 0U) && ((InterlockedAnd((volatile LONG *)&um_state[4], ~2) & 2) != 0);
                    if (!ce2_need) {
                        ce2_pend = um_state[17];
                        ce2_synced = um_state[18];
                        ce2_need = (ce2_pend != 0U && (int32_t)(ce2_pend - ce2_synced) > 0);
                    }
                    if (ce2_need) data_dirty = 1;
                    uint32_t prev_tag = um_state[0];
                    gcl_rs_um_tag_step rs_step = {0};
                    gcl_cuda_rs_ring_step_tag(&dc->um_ring, prev_tag, um_state[1], &rs_step);
                    uint32_t tag = rs_step.tag;
                    uint32_t cb3_bytes = um_state[9];
                    uint32_t cb4_bytes = um_state[10];
                    const uint64_t va_sem = 0x8040400000ULL + 12ULL * 4096ULL;
                    const uint64_t va_cb3 = 0xBF80410000ULL;
                    const uint64_t va_cb4 = 0xBF80420000ULL;
                    if (rs_step.wrapped) *sem = 0U;

                    for (uint32_t s = 0; s < n; s++) {
                        const GCL6_LAUNCH_EX *l = &dc->batch[s];
                        uint32_t slot = slot_base + s;
                        uint64_t va_cb = use_ext
                            ? (dc->um_ext_va + (uint64_t)slot * 8192ULL)
                            : (0x8040400000ULL + (16ULL + (uint64_t)slot * 2ULL) * 4096ULL);
                        uint32_t *cb = use_ext
                            ? (uint32_t *)(dc->um_ext_cpu + (size_t)slot * 8192U)
                            : (uint32_t *)((uint8_t *)(uintptr_t)dc->um.cb0_va + (size_t)slot * 8192U);
                        uint32_t *qmd = use_ext
                            ? (uint32_t *)(dc->um_ext_cpu + 0x800000U + (size_t)slot * 256U)
                            : (uint32_t *)((uint8_t *)(uintptr_t)dc->um.qmd0_va + (size_t)slot * 4096U);
                        uint32_t raw_packed = (l->prog_id == 0xFFFFU) ? copy_regs : l->regs;
                        uint32_t raw_regs = raw_packed & 0xFFU;
                        uint32_t barriers = (raw_packed >> 8) & 0x1FU;
                        uint32_t carve_hint = (raw_packed >> 13) & 0x7U;
                        if (barriers == 0U) barriers = 1U;
                        if (barriers > 16U) barriers = 16U;
                        uint32_t regs = (raw_regs < 16U) ? 16U : (raw_regs > 255U ? 255U : raw_regs);
                        uint32_t max_smem = um_state[29] ? um_state[29] : ((dc->max_smem_per_sm > 0) ? (uint32_t)dc->max_smem_per_sm : 102400U);
                        uint32_t max_smem_cfg = gcl_um_smem_cfg_for_bytes(max_smem);
                        uint32_t smem_aligned = (l->shared_bytes + 255U) & ~255U;
                        uint32_t smem_cfg = gcl_um_smem_cfg_for_bytes(smem_aligned);
                        uint32_t target_smem_cfg = gcl_um_calc_smem_target_cfg(dc, max_smem, smem_aligned, regs, l->block[0], l->block[1], l->block[2], carve_hint);
                        uint64_t s_code_va = (l->prog_id == 0xFFFFU) ? copy_code_va : dc->batch_code_va[s];
                        uint64_t s_cb2_va = dc->batch_cb2_va[s];
                        uint32_t s_cb2_sz = dc->batch_cb2_sz[s];

                        gcl_rs_um_qmd_spec spec = {0};
                        if (dc->batch_ext_cb_va[s] == 0ULL) {
                            gcl_cuda_rs_um_cb0_fill((uint8_t *)cb, 0x160U + 4096U, l->block, l->grid, va_cb,
                                l->params, (l->param_bytes && l->param_bytes <= 4096U) ? l->param_bytes : 0U);
                        }
                        spec.block[0] = l->block[0]; spec.block[1] = l->block[1]; spec.block[2] = l->block[2];
                        spec.grid[0] = l->grid[0]; spec.grid[1] = l->grid[1]; spec.grid[2] = l->grid[2];
                        spec.shared_bytes = l->shared_bytes;
                        spec.regs_packed = raw_packed;
                        spec.lmem_bytes = l->lmem_bytes;
                        spec.max_smem = max_smem;
                        spec.target_smem_cfg = target_smem_cfg;
                        spec.data_dirty = data_dirty ? 1U : 0U;
                        spec.is_first = (s == 0U) ? 1U : 0U;
                        spec.is_last = (s + 1U == n) ? 1U : 0U;
                        spec.sass_ver = gcl_cuda_rs_qmd_sass_version_for_boot0(dc->boot0);
                        spec.cb0_va = dc->batch_ext_cb_va[s] ? dc->batch_ext_cb_va[s] : va_cb;
                        spec.cb0_size_bytes = dc->batch_ext_cb_va[s] ? dc->batch_ext_cb_sz[s] : 0U;
                        spec.next_qmd_va = (s + 1U < n)
                            ? (use_ext
                                ? (dc->um_ext_va + 0x800000ULL + (uint64_t)(slot + 1U) * 256ULL)
                                : (0x8040400000ULL + (144ULL + (uint64_t)(slot + 1U)) * 4096ULL))
                            : 0ULL;
                        spec.sem_va = va_sem;
                        spec.sem_tag = tag;
                        spec.code_bytes = (l->prog_id == 0xFFFFU) ? 0U : dc->batch_code_bytes[s];
                        spec.code_va = s_code_va;
                        spec.cb2_va = s_cb2_va;
                        spec.cb2_bytes = s_cb2_sz;
                        spec.cb3_va = (dc->batch_cb3_va[s] && dc->batch_cb3_sz[s]) ? dc->batch_cb3_va[s] : va_cb3;
                        spec.cb3_bytes = (dc->batch_cb3_va[s] && dc->batch_cb3_sz[s]) ? dc->batch_cb3_sz[s] : cb3_bytes;
                        spec.cb4_va = (dc->batch_cb4_va[s] && dc->batch_cb4_sz[s]) ? dc->batch_cb4_va[s] : va_cb4;
                        spec.cb4_bytes = (dc->batch_cb4_va[s] && dc->batch_cb4_sz[s]) ? dc->batch_cb4_sz[s] : cb4_bytes;
                        gcl_cuda_rs_um_qmd_build_node(qmd, 64U, &spec);
                        (void)max_smem_cfg; (void)smem_aligned; (void)smem_cfg; (void)barriers;
                    }

                    uint64_t va_qmd_head = use_ext
                        ? (dc->um_ext_va + 0x800000ULL + (uint64_t)slot_base * 256ULL)
                        : (0x8040400000ULL + (144ULL + (uint64_t)slot_base) * 4096ULL);
                    uint32_t *push = use_ext
                        ? (uint32_t *)(dc->um_ext_cpu + 0x840000U + (size_t)push_slot * 256U)
                        : (uint32_t *)((uint8_t *)(uintptr_t)dc->um.push_va + (size_t)push_slot * 256U);
                    int32_t need_prev_wait = (um_state[31] == 0U && prev_tag != 0U && tag != 1U && (int32_t)(*sem - prev_tag) < 0) ? 1 : 0;
                    int32_t need_ce2_wait = 0;
                    if (ce2_need) {
                        volatile uint32_t *ce2_sem = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x380);
                        if ((int32_t)(*ce2_sem - ce2_pend) < 0) need_ce2_wait = 1;
                        if (!ce2_synced || (int32_t)(ce2_pend - ce2_synced) > 0) um_state[18] = ce2_pend;
                    }
                    int32_t need_state = (um_state[30] == 0U) ? 1 : 0;
                    uint32_t nw = (uint32_t)gcl_cuda_rs_pb_emit_um_batch(
                        push, 64U, need_prev_wait, va_sem, prev_tag,
                        need_ce2_wait, va_sem + 0x380ULL, ce2_pend,
                        need_state, um_state[20], lmem_va, lmem_tpc,
                        (um_state[24] & 1U) ? 1 : 0, 0xBF80448000ULL, 0xBF80440000ULL,
                        va_qmd_head);
                    if (need_state) um_state[30] = 1U;

                    uint64_t va_push = use_ext
                        ? (dc->um_ext_va + 0x840000ULL + (uint64_t)push_slot * 256ULL)
                        : (0x8040400000ULL + 208ULL * 4096ULL + (uint64_t)push_slot * 256ULL);

                    int32_t ext_slots[GCL_MAX_BATCH / 2U];
                    for (uint32_t s = 0; s < n; s++) {
                        ext_slots[s] = (dc->batch_ext_cb_va[s] != 0ULL) ? dc->batch_ext_cb_slot[s] : -1;
                        dc->batch_ext_cb_va[s] = 0ULL;
                        dc->batch_ext_cb_sz[s] = 0U;
                        dc->batch_ext_cb_slot[s] = -1;
                    }
                    gcl_rs_um_commit_out rs_commit = {0};
                    gcl_cuda_rs_ring_commit_batch_ex(&dc->um_ring, slot_base, push_slot, n, tag, ext_slots, n,
                                                     cap_slots, cap_push, shared_kmd_banks, &rs_commit);

                    um_state[0] = rs_commit.tag;
                    if (shared_kmd_banks) {
                        um_state[5] = rs_commit.state_bank_flag;
                        if (rs_commit.update_bt0) um_state[6] = rs_commit.tag;
                        if (rs_commit.update_bt1) um_state[7] = rs_commit.tag;
                    }
                    um_state[8] = tag;
                    um_state[31] = 0U;
                    gcl_um_submit_gpfifo_entry_locked(dc, va_push, nw);
                    if (gcl_env_flags() & GCL_ENV_HIST_BATCH) {
                        gcl_hist_batch_t *hb = &g_hist_batch[g_hist_idx++ & 3U];
                        hb->tag = tag;
                        hb->n = (n <= 32U) ? n : 32U;
                        for (uint32_t k = 0; k < hb->n; k++) {
                            const GCL6_LAUNCH_EX *x = &dc->batch[k];
                            hb->it[k].pid = x->prog_id;
                            hb->it[k].g[0] = x->grid[0]; hb->it[k].g[1] = x->grid[1]; hb->it[k].g[2] = x->grid[2];
                            hb->it[k].b[0] = x->block[0]; hb->it[k].b[1] = x->block[1]; hb->it[k].b[2] = x->block[2];
                            hb->it[k].regs = x->regs;
                            hb->it[k].sh = x->shared_bytes;
                            hb->it[k].lmem = x->lmem_bytes;
                            hb->it[k].pb = x->param_bytes;
                        }
                    }
                    dc->hw_pending = 1;
                    dc->pending_tag = tag;
                    dc->um_dirty = 1;
                    for (uint32_t k = 0; k < n; k++) {
                        if (dc->batch_stream[k]) {
                            gcl_stream_mark_gr(dc->batch_stream[k], dc->um_epoch, tag);
                            dc->batch_stream[k] = NULL;
                        }
                    }
                    if (ucs) LeaveCriticalSection(ucs);
                    if (g_um_stats) InterlockedIncrement64(&g_st_um);
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                    return CUDA_SUCCESS;
                }
        }
        if (ucs) LeaveCriticalSection(ucs);
    }

    for (uint32_t s = 0; s < n; s++) {
        if (dc->batch_ext_cb_va[s] != 0ULL) {
            volatile uint32_t *ust = (dc->um_ready && dc->um.sem_va) ? (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100) : NULL;
            fprintf(stderr, "[nvcuda] WARN ext-CB0 fell back to kernel! dev=%d s=%u pid=%u pb=%u lmem=%u um_ready=%d tlbd=%u usel=%u/%u code_va=0x%llx\n",
                    dev, s, dc->batch[s].prog_id, dc->batch[s].param_bytes, dc->batch[s].lmem_bytes,
                    dc->um_ready, ust ? ust[4] : 0U, ust ? ust[3] : 0U, dc->um.userd_sel,
                    (unsigned long long)dc->batch_code_va[s]);
            fflush(stderr);
        }
        dc->batch_ext_cb_va[s] = 0ULL;
        dc->batch_ext_cb_sz[s] = 0U;
        dc->batch_ext_cb_slot[s] = -1;
    }
    if (n == 1 && dc->batch[0].prog_id != 0xFFFFU &&
        dc->um_ready && !dc->um_dirty && !dc->hw_pending && !dc->batch[0].shared_bytes &&
        (dc->batch[0].regs >> 8) <= 1U &&
        dc->batch[0].param_bytes <= (4096U - 0x160U) &&
        dc->batch[0].prog_id != 0 && dc->batch[0].prog_id == dc->um_last_pid) {
        GCL6_LAUNCH_EX *ex = &dc->batch[0];
        if (!gcl_ioctl(dc->h, IOCTL_GCL6_LAUNCH_FAST,
                             ex, sizeof(GCL6_LAUNCH_EX),
                             NULL, 0, &ret, NULL)) {
            DWORD gle = GetLastError();
            uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_HW_STATUS, 0, 0, 0, 0, 0, 0 }, rep[8] = { 0 };
            GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
            DWORD r2 = 0;
            gcl_ioctl(dc->h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &r2, NULL);
            fprintf(stderr, "[nvcuda] LAUNCH_FAST fail gle=%lu pid=%u g=%u,%u,%u b=%u,%u,%u regs=%u sh=%u lm=%u pb=%u ready=%llu rc=%d sem=%llu exc=%08x st=%08x addr=%08x data=%08x\n",
                    (unsigned long)gle, ex->prog_id, ex->grid[0], ex->grid[1], ex->grid[2],
                    ex->block[0], ex->block[1], ex->block[2], ex->regs, ex->shared_bytes, ex->lmem_bytes, ex->param_bytes,
                    (unsigned long long)rep[2], (int32_t)(uint32_t)rep[3],
                    (unsigned long long)rep[4], (uint32_t)rep[6], (uint32_t)(rep[6] >> 32),
                    (uint32_t)rep[7], (uint32_t)(rep[7] >> 32));
            fflush(stderr);
            if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
            return CUDA_ERROR_UNKNOWN;
        }
        if (dc->um_ready) {
            dc->um_last_pid = ex->prog_id;
            dc->um_dirty = 0;
        }
        if (g_um_stats) InterlockedIncrement64(&g_st_fast);
        dc->hw_pending = 0;
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return CUDA_SUCCESS;
    }
    if (g_um_stats) InterlockedIncrement64(&g_st_batch);
    GCL6_LAUNCH_BATCH b;
    memset(&b, 0, sizeof(b));
    b.magic = GCL6_MAGIC;
    b.count = n;
    b.pad = 0U; /* Async GPU submission: overlaps GPU execution with CPU threads */
    b.items_ptr = (uint64_t)(uintptr_t)dc->batch;
    if (!gcl_ioctl(dc->h, IOCTL_GCL6_LAUNCH_BATCH, &b, sizeof(b), &b, sizeof(b), &ret, NULL)) {
        uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_HW_STATUS, 0, 0, 0, 0, 0, 0 }, rep[8] = { 0 };
        GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
        DWORD r2 = 0;
        gcl_ioctl(dc->h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &r2, NULL);
        dump_hang_diag(dc->h, "BATCH");
        if (wf_on() && g_wf_flag) {
            void *fp = find_uva_host_ptr((CUdeviceptr)g_wf_flag);
            fprintf(stderr, "[WF-FAIL] flag=%llx want=%u hp=%p cur=%u\n",
                    (unsigned long long)g_wf_flag, g_wf_want, fp, fp ? *(volatile uint32_t *)fp : 0xDEADU);
        }
        fprintf(stderr, "[nvcuda] batch fail n=%u ready=%llu rc=%d sem=%llu put=%u rl=%u exc=%08x st=%08x addr=%08x data=%08x\n",
                n, (unsigned long long)rep[2], (int32_t)(uint32_t)rep[3],
                (unsigned long long)rep[4], (uint32_t)rep[5], (uint32_t)(rep[5] >> 32),
                (uint32_t)rep[6], (uint32_t)(rep[6] >> 32),
                (uint32_t)rep[7], (uint32_t)(rep[7] >> 32));
        for (uint32_t i = 0; i < n && i < 16; i++) {
            GCL6_LAUNCH_EX *it = &dc->batch[i];
            fprintf(stderr, "[nvcuda]   it[%u]: pid=%u cva=0x%llx g=%u,%u,%u b=%u,%u,%u regs=%u sh=%u lm=%u pb=%u\n",
                    i, it->prog_id, (unsigned long long)dc->batch_code_va[i],
                    it->grid[0], it->grid[1], it->grid[2],
                    it->block[0], it->block[1], it->block[2], it->regs, it->shared_bytes, it->lmem_bytes, it->param_bytes);
        }
        fflush(stderr);
        int is_hw_fault = ((rep[2] & 1ULL) != 0ULL) && ((int32_t)(uint32_t)rep[3] != 0);
        if (is_hw_fault) dc->sticky_err = 719;
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return is_hw_fault ? (CUresult)719 : CUDA_ERROR_UNKNOWN;
    }
    if (gcl_env_flags() & GCL_ENV_HIST_BATCH) {
        gcl_hist_batch_t *hb = &g_hist_batch[g_hist_idx++ & 3U];
        hb->tag = (uint32_t)b.rep[3];
        hb->n = (n <= 32U) ? n : 32U;
        for (uint32_t k = 0; k < hb->n; k++) {
            const GCL6_LAUNCH_EX *x = &dc->batch[k];
            hb->it[k].pid = x->prog_id;
            hb->it[k].g[0] = x->grid[0]; hb->it[k].g[1] = x->grid[1]; hb->it[k].g[2] = x->grid[2];
            hb->it[k].b[0] = x->block[0]; hb->it[k].b[1] = x->block[1]; hb->it[k].b[2] = x->block[2];
            hb->it[k].regs = x->regs;
            hb->it[k].sh = x->shared_bytes;
            hb->it[k].lmem = x->lmem_bytes;
            hb->it[k].pb = x->param_bytes;
        }
    }
    dc->um_dirty = 1;
    dc->hw_pending = 1;
    dc->pending_tag = (uint32_t)b.rep[3];
    for (uint32_t k = 0; k < n; k++) {
        if (dc->batch_stream[k]) {
            gcl_stream_mark_gr(dc->batch_stream[k], dc->um_epoch, dc->pending_tag);
            dc->batch_stream[k] = NULL;
        }
    }
    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
    return CUDA_SUCCESS;
}

static void dump_hang_diag(HANDLE h, const char *tag) {
    uint64_t r2[8] = {0}, r3[8] = {0}, r4[8] = {0}, r5[8] = {0}, r6[8] = {0}, r7[8] = {0}, r8[8] = {0};
    for (uint64_t sel = 2; sel <= 8; sel++) {
        uint64_t pq[8] = { GCL6_MAGIC, GCL6_OP_HW_STATUS, sel, 0,0,0,0,0 };
        uint64_t *dst = (sel==2)?r2:((sel==3)?r3:((sel==4)?r4:((sel==5)?r5:((sel==6)?r6:((sel==7)?r7:r8)))));
        GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)pq, 64, 0, (uint64_t)(uintptr_t)dst, 64, 0,0,0,0 };
        DWORD pret = 0;
        gcl_ioctl(h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &pret, NULL);
    }
    fprintf(stderr, "[HANG %s] mmu_cf8=%08x nr_put=%08x nr_get=%08x nr_lo=%08x nr_hi=%08x nr_sz=%08x gr_intr=%08x gr_st=%08x\n",
            tag, (uint32_t)r2[2], (uint32_t)(r2[2]>>32), (uint32_t)r2[3],
            (uint32_t)(r2[3]>>32), (uint32_t)r2[4], (uint32_t)(r2[4]>>32),
            (uint32_t)r2[5], (uint32_t)(r2[5]>>32));
    fprintf(stderr, "[HANG %s] wtag=%u sem=%u gpGet=%u gpPut=%u hwPut=%u gh=%u bk=(%u,%u) ce2p=%u ce2s=%u ce2n=%u ce2gr=%u nxt=%u lmem=%llx/%u\n",
            tag, (uint32_t)r2[6], (uint32_t)(r2[6]>>32),
            (uint32_t)(r2[7] & 0xFFFFU), (uint32_t)((r2[7]>>16) & 0xFFFFU),
            (uint32_t)((r2[7]>>32) & 0xFFFFU), (uint32_t)((r2[7]>>48) & 0xFFFFU),
            (uint32_t)r3[5], (uint32_t)(r3[5]>>32),
            (uint32_t)r3[6], (uint32_t)(r3[6]>>32),
            (uint32_t)(r4[6]>>32), (uint32_t)r4[7], (uint32_t)(r4[7]>>32),
            (unsigned long long)r3[7], (uint32_t)r4[6]);
    fprintf(stderr, "[HANG %s] ev_cnt=%u last_fn=0x%x rc_cnt=%u xid=%u ch=%u other_fn=0x%x nb=%u tlbd=%u\n",
            tag, (uint32_t)r5[2], (uint32_t)(r5[2]>>32),
            (uint32_t)r5[3], (uint32_t)(r5[3]>>32),
            (uint32_t)r5[4], (uint32_t)r5[7], (uint32_t)r5[5], (uint32_t)(r5[5]>>32));
    fprintf(stderr, "[HANG %s] rc_pay=[%08x %08x %08x %08x] ev_pay=[%08x %08x %08x %08x %08x %08x %08x %08x]\n",
            tag, (uint32_t)r6[2], (uint32_t)(r6[2]>>32), (uint32_t)r6[3], (uint32_t)(r6[3]>>32),
            (uint32_t)r6[4], (uint32_t)(r6[4]>>32), (uint32_t)r6[5], (uint32_t)(r6[5]>>32),
            (uint32_t)r6[6], (uint32_t)(r6[6]>>32), (uint32_t)r6[7], (uint32_t)(r6[7]>>32));
    fprintf(stderr, "[HANG %s] ring=[%016llx, %016llx, %016llx] push=%08x %08x %08x %08x %08x %08x %08x %08x\n",
            tag, (unsigned long long)r3[2], (unsigned long long)r3[3], (unsigned long long)r3[4],
            (uint32_t)r4[2], (uint32_t)(r4[2]>>32), (uint32_t)r4[3], (uint32_t)(r4[3]>>32),
            (uint32_t)r4[4], (uint32_t)(r4[4]>>32), (uint32_t)r4[5], (uint32_t)(r4[5]>>32));
    fprintf(stderr, "[HANG %s] 100e20: %08x %08x %08x %08x %08x %08x %08x %08x | %08x %08x %08x %08x %08x %08x %08x %08x\n",
            tag, (uint32_t)r7[2], (uint32_t)(r7[2]>>32), (uint32_t)r7[3], (uint32_t)(r7[3]>>32),
            (uint32_t)r7[4], (uint32_t)(r7[4]>>32), (uint32_t)r7[5], (uint32_t)(r7[5]>>32),
            (uint32_t)r7[6], (uint32_t)(r7[6]>>32), (uint32_t)r7[7], (uint32_t)(r7[7]>>32),
            (uint32_t)r8[2], (uint32_t)(r8[2]>>32), (uint32_t)r8[3], (uint32_t)(r8[3]>>32));
    fprintf(stderr, "[HANG %s] 100cf0: %08x %08x %08x %08x %08x %08x %08x %08x\n",
            tag, (uint32_t)r8[4], (uint32_t)(r8[4]>>32), (uint32_t)r8[5], (uint32_t)(r8[5]>>32),
            (uint32_t)r8[6], (uint32_t)(r8[6]>>32), (uint32_t)r8[7], (uint32_t)(r8[7]>>32));
    for (int i = 0; i < g_ndevs; i++) {
        if (g_devs[i].h == h) {
            const char *lk = g_devs[i].last_kern_fn ? gcl_fn_name(g_devs[i].last_kern_fn) : "";
            const char *n0 = gcl_seg_node_name(g_devs[i].last_seg_fn0, g_devs[i].last_seg_pid0);
            const char *n1 = gcl_seg_node_name(g_devs[i].last_seg_fn1, g_devs[i].last_seg_pid1);
            fprintf(stderr, "[HANG %s] last_kern='%s' last_seg=(h=%u cnt=%u n0='%s' n1='%s')\n",
                    tag, lk, g_devs[i].last_seg_handle, g_devs[i].last_seg_count, n0, n1);
            break;
        }
    }
    if (gcl_env_flags() & GCL_ENV_HIST_BATCH) {
        static int g_hist_dumped = 0;
        if (g_hist_dumped < 2) {
            int hdev = 0;
            for (int i = 0; i < g_ndevs; i++) {
                if (g_devs[i].h == h) { hdev = i; break; }
            }
            g_hist_dumped++;
            for (uint32_t hi = 0; hi < 4U; hi++) {
                uint32_t slot = (g_hist_idx + hi) & 3U;
                const gcl_hist_batch_t *hb = &g_hist_batch[slot];
                if (!hb->n) continue;
                fprintf(stderr, "[hist] tag=%u n=%u\n", hb->tag, hb->n);
                for (uint32_t k = 0; k < hb->n && k < 32U; k++) {
                    const gcl_hist_item_t *x = &hb->it[k];
                    const char *kn = gcl_lookup_prog_name(hdev, x->pid);
                    fprintf(stderr, "  [%u] pid=%u g=%u,%u,%u b=%u,%u,%u regs=0x%x sh=%u lm=%u pb=%u name='%s'\n",
                            k, x->pid, x->g[0], x->g[1], x->g[2], x->b[0], x->b[1], x->b[2],
                            x->regs, x->sh, x->lmem, x->pb, kn ? kn : "?");
                }
            }
        }
    }
    fflush(stderr);
}

static __declspec(thread) const char *g_sync_why = "?";
static __declspec(thread) char g_sync_why_buf[96];
static CUresult sync_dev_hw_impl(int dev, int *out_via_um);
static CUresult sync_dev_hw(int dev) {
    gcl_prof_inc(GCL_PROF_SYNC_WAITS);
    if (!qpc_prof_on()) { int dummy = 0; return sync_dev_hw_impl(dev, &dummy); }
    int bkt = g_qp_sync_bkt;
    if (bkt < 0 || bkt >= QP_SYNC_BUCKETS) bkt = QP_SYNC_OTHER;
    g_qp_sync_bkt = QP_SYNC_OTHER;
    if (bkt == QP_SYNC_OTHER && g_sync_why) {
        if (strcmp(g_sync_why, "stream_sync") == 0) bkt = QP_SYNC_STREAM;
        else if (strcmp(g_sync_why, "ctx_sync") == 0) bkt = QP_SYNC_CTX;
        else if (strcmp(g_sync_why, "graph_h2d") == 0) bkt = QP_SYNC_GRAPH_H2D;
        else if (strcmp(g_sync_why, "h2d_uva_async") == 0) bkt = QP_SYNC_HTOD;
    }
    int via_um = 0;
    LONG64 t0 = qp_now();
    CUresult r = sync_dev_hw_impl(dev, &via_um);
    LONG64 dt = qp_now() - t0;
    LONG64 _sc = InterlockedIncrement64(&g_qp_sync_cnt); if ((_sc % 500) == 0) gcl_qpc_prof_dump();
    InterlockedAdd64(&g_qp_sync_ticks, dt);
    if (via_um == 1) InterlockedIncrement64(&g_qp_sync_um);
    else if (via_um == 2) InterlockedIncrement64(&g_qp_sync_ioctl);
    InterlockedIncrement64(&g_qp_sync_bcnt[bkt]);
    InterlockedAdd64(&g_qp_sync_bticks[bkt], dt);
    return r;
}
static CUresult sync_dev_hw_impl(int dev, int *out_via_um) {
    if (dev < 0 || dev >= g_ndevs) return CUDA_SUCCESS;
    gcl_drv_dev *dc = &g_devs[dev];
    int use_dev_cs = dc->dev_cs_init;
    if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
    if (dc->d2d_q_cnt) { CUresult dr = flush_dev_d2d_q(dev); if (dr != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return dr; } }
    if (dc->w32_cnt) { CUresult wr = flush_dev_w32_why(dev, 1); if (wr != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return wr; } }
    if (!dc->hw_pending) {
        g_sync_why = "?";
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return CUDA_SUCCESS;
    }
    if (dc->um_ready) {
        volatile uint32_t *sem = (volatile uint32_t *)(uintptr_t)dc->um.sem_va;
        volatile uint32_t *um_state = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
        volatile uint32_t *ce2_sem = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x380);
        uint32_t target = dc->pending_tag;
        uint32_t ce2_t = um_state[17];
        uint64_t snap_epoch = dc->um_epoch;
        if (target != 0U || ce2_t != 0U) {
            int done = ((target == 0U || (int32_t)(*sem - target) >= 0) &&
                        (ce2_t == 0U || (int32_t)(*ce2_sem - ce2_t) >= 0));
            if (!done) {
                /* Release dev_cs during pure read-only semaphore poll so concurrent
                 * streams/threads on this device are never blocked while waiting for GPU. */
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                uint32_t spins = 0U;
                LONGLONG q_start = 0;
                int past_spin_budget = 0;
                ULONGLONG t_sy0 = 0ULL;
                while ((target != 0U && (int32_t)(*sem - target) < 0) ||
                       (ce2_t != 0U && (int32_t)(*ce2_sem - ce2_t) < 0)) {
                    _mm_pause();
                    if ((++spins & 1023U) == 0U) {
                        if (!past_spin_budget) {
                            LONGLONG budget = gcl_um_spin_budget_ticks();
                            LARGE_INTEGER qn;
                            QueryPerformanceCounter(&qn);
                            if (!q_start) {
                                q_start = qn.QuadPart;
                            } else if (qn.QuadPart - q_start >= budget || spins >= 65536U) {
                                past_spin_budget = 1;
                            }
                        }
                        if (past_spin_budget && (spins & 4095U) == 0U) {
                            ULONGLONG now = GetTickCount64();
                            if (!t_sy0) t_sy0 = now;
                            else if (now - t_sy0 >= 3000ULL) break;
                            Sleep(0);
                        }
                    }
                }
                done = ((target == 0U || (int32_t)(*sem - target) >= 0) &&
                        (ce2_t == 0U || (int32_t)(*ce2_sem - ce2_t) >= 0));
                if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
            }
            if (done) {
                if (dc->um_epoch == snap_epoch && dc->pending_tag == target &&
                    (!dc->um_ready || um_state[17] == ce2_t)) {
                    dc->hw_pending = 0;
                    dc->pending_tag = 0;
                    dc->d2h_first = dc->d2h_end = 0;
                    dc->h2d_ring_gr_tag[0] = dc->h2d_ring_gr_tag[1] = 0U;
                    dc->gr_multi_stream = 0;
                    dc->gr_all_nonblocking = 1;
                    dc->last_gr_stream = 0ULL;
                }
                if (out_via_um) *out_via_um = 1;
                g_sync_why = "?";
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                return CUDA_SUCCESS;
            }
            if (dc->um_epoch != snap_epoch) {
                g_sync_why = "?";
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                return dc->sticky_err ? (CUresult)dc->sticky_err : CUDA_SUCCESS;
            }
        }
    }
    /* Keep pending visible until the blocking sync actually returns. */
    if (out_via_um) *out_via_um = 2;
    uint64_t r = 0;
    int failed = drv_req(dc->h, GCL6_OP_SYNC, 0, 0, NULL, 0, &r, NULL) != 0;
    dc->hw_pending = 0;
    dc->pending_tag = 0;
    if (!failed) dc->d2h_first = dc->d2h_end = 0;
    dc->h2d_ring_gr_tag[0] = dc->h2d_ring_gr_tag[1] = 0U;
    dc->gr_multi_stream = 0;
    dc->gr_all_nonblocking = 1;
    dc->last_gr_stream = 0ULL;
    if (failed) {
        uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_HW_STATUS, 0, 0, 0, 0, 0, 0 }, rep[8] = { 0 };
        GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
        DWORD r2 = 0;
        if (gcl_ioctl(dc->h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &r2, NULL)) {
            fprintf(stderr, "[nvcuda] SYNC fail dev=%d ready=%llu rc=%d sem=%llu put=%u rl=%u exc=%08x st=%08x addr=%08x data=%08x why=%s last_kern='%s' last_seg=(h=%u cnt=%u)\n",
                    dev, (unsigned long long)rep[2], (int32_t)(uint32_t)rep[3],
                    (unsigned long long)rep[4], (uint32_t)rep[5], (uint32_t)(rep[5] >> 32),
                    (uint32_t)rep[6], (uint32_t)(rep[6] >> 32),
                    (uint32_t)rep[7], (uint32_t)(rep[7] >> 32),
                    g_sync_why ? g_sync_why : "?",
                    dc->last_kern_fn ? gcl_fn_name(dc->last_kern_fn) : "", dc->last_seg_handle, dc->last_seg_count);
            fflush(stderr);
            dump_hang_diag(dc->h, "SYNC");
        }
        /* Invalidate the old fence namespace even if reset itself fails. */
        ++dc->um_epoch;
        dc->um_ready = 0;
        if (drv_req(dc->h, GCL6_OP_RESET_CHANNEL, 0, 0, NULL, 0, NULL, NULL) == 0) {
            if (!dc->dev_cs_init) { InitializeCriticalSection(&dc->dev_cs); dc->dev_cs_init = 1; }
            dc->um_dirty = 1;
        }
        dc->sticky_err = 719;
        g_sync_why = "?";
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return 719 /* (CUresult)719 */;
    }
    g_sync_why = "?";
    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
    return CUDA_SUCCESS;
}

static CUresult flush_queued_batches_only(void) {
    CUresult rc = CUDA_SUCCESS;
    for (int i = 0; i < g_ndevs; i++) {
        if (g_devs[i].d2d_q_cnt) {
            CUresult r = flush_dev_d2d_q(i);
            if (r != CUDA_SUCCESS) rc = r;
        }
        if (g_devs[i].w32_cnt) {
            CUresult r = flush_dev_w32_why(i, 0);
            if (r != CUDA_SUCCESS) rc = r;
        }
        if (g_devs[i].nbatch) {
            CUresult r = flush_dev_batch(i);
            if (r != CUDA_SUCCESS) rc = r;
        }
    }
    return rc;
}

static CUresult flush_all_batches(void) {
    CUresult rc = flush_queued_batches_only();
    for (int i = 0; i < g_ndevs; i++) {
        if (g_devs[i].hw_pending) {
            CUresult r = sync_dev_hw(i);
            if (r != CUDA_SUCCESS) rc = r;
        }
    }
    return rc;
}

static void ensure_cs(void) {
    if (!g_cs_init) {
        InitializeCriticalSection(&g_cs);
        InitializeCriticalSection(&g_um_cs);
        InitializeCriticalSection(&g_uva_cs);
        g_cs_init = 1;
    }
}

static int drv_req_full(HANDLE h, uint64_t op, uint64_t a0, uint64_t a1,
                        const void *put, uint32_t put_len, uint64_t rep_out[8]) {
    uint64_t hdr[8] = { GCL6_MAGIC, op, a0, a1, 0, 0, 0, 0 };
    uint64_t rep[8] = { 0 };
    GCL6_REQ_PKT pkt = {
        (uint64_t)(uintptr_t)hdr, 64, 0,
        (uint64_t)(uintptr_t)rep, 64, 0,
        (uint64_t)(uintptr_t)put, put_len, 0
    };
    DWORD ret = 0;
    if (!gcl_ioctl(h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL))
        return -1;
    if (rep_out) memcpy(rep_out, rep, sizeof(rep));
    return 0;
}

static int drv_req_hdr(HANDLE h, const uint64_t hdr_in[8], const void *put, uint32_t put_len, uint64_t rep_out[8]) {
    uint64_t hdr[8];
    uint64_t rep[8] = { 0 };
    memcpy(hdr, hdr_in, sizeof(hdr));
    GCL6_REQ_PKT pkt = {
        (uint64_t)(uintptr_t)hdr, 64, 0,
        (uint64_t)(uintptr_t)rep, 64, 0,
        (uint64_t)(uintptr_t)put, put_len, 0
    };
    DWORD ret = 0;
    if (!gcl_ioctl(h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL))
        return -1;
    if (rep_out) memcpy(rep_out, rep, sizeof(rep));
    return 0;
}

static int drv_req(HANDLE h, uint64_t op, uint64_t a0, uint64_t a1,
                   const void *put, uint32_t put_len, uint64_t *v2, uint64_t *v3) {
    uint64_t rep[8] = { 0 };
    if (drv_req_full(h, op, a0, a1, put, put_len, rep) != 0) return -1;
    if (v2) *v2 = rep[2];
    if (v3) *v3 = rep[3];
    return 0;
}

static gcl_drv_buf *find_buf_dev(uint64_t va, int dev, uint64_t *off) {
    gcl_drv_buf *lb = g_last_buf;
    if (lb && lb->used && (dev < 0 || lb->dev == dev) && va >= lb->va && va < lb->va + lb->len) {
        if (off) *off = va - lb->va;
        return lb;
    }
    int lim = g_buf_hwm; if (lim > GCL_MAX_BUFS) lim = GCL_MAX_BUFS;
    for (int i = 0; i < lim; i++) {
        if (g_bufs[i].used && (dev < 0 || g_bufs[i].dev == dev) &&
            va >= g_bufs[i].va && va < g_bufs[i].va + g_bufs[i].len) {
            g_last_buf = &g_bufs[i];
            if (off) *off = va - g_bufs[i].va;
            return &g_bufs[i];
        }
    }
    return NULL;
}

static void *g_et_primary_ctx[GCL_MAX_DEVS] = { 0 };
static void *get_et_primary_ctx(int dev);

/* Explicit peer endpoints must never fall back to the current GPU:
 * different devices can own identical numerical VAs. */
static int gcl_context_ordinal(CUcontext ctx) {
    if (!ctx) return -1;
    for (int i = 0; i < g_ndevs; i++) {
        if (ctx == &g_devs[i].ctx_marker || (g_et_primary_ctx[i] && ctx == g_et_primary_ctx[i])) return i;
    }
    return -1;
}
static int ctx_to_dev(CUcontext ctx) {
    int dev = gcl_context_ordinal(ctx);
    return dev < 0 ? g_cur_dev : dev;
}

static gcl_drv_buf *find_buf_cur_first(uint64_t va, uint64_t *off) {
    gcl_drv_buf *b = find_buf_dev(va, g_cur_dev, off);
    return b ? b : find_buf_dev(va, -1, off);
}

static int gcl_lz4_decompress(const uint8_t *src, size_t src_len, uint8_t *dst, size_t dst_len) {
    return gcl_cuda_rs_lz4_decompress(src, src_len, dst, dst_len);
}

static void mod_ensure_cubin(CUmodule hmod) {
    if (!hmod) return;
    gcl_rs_mod_info mi;
    if (gcl_cuda_rs_mod_get_info((uint64_t)(uintptr_t)hmod, &mi) != CUDA_SUCCESS) return;
    if (mi.cubin_ptr || !mi.comp_buf_ptr || !mi.uncomp_len) return;
    const uint8_t *comp_buf = (const uint8_t *)(uintptr_t)mi.comp_buf_ptr;
    uint8_t *dec = (uint8_t *)malloc(mi.uncomp_len);
    if (!dec) return;
    int ok = 0;
    if (mi.comp_is_zstd) {
        size_t csz = (mi.comp_sz > 0 && mi.comp_sz <= mi.comp_len) ? mi.comp_sz : mi.comp_len;
        size_t zr = ZSTD_decompress(dec, mi.uncomp_len, comp_buf, csz);
        if (ZSTD_isError(zr)) {
            size_t fsz_z = ZSTD_findFrameCompressedSize(comp_buf, mi.comp_len);
            if (!ZSTD_isError(fsz_z) && fsz_z <= mi.comp_len) {
                zr = ZSTD_decompress(dec, mi.uncomp_len, comp_buf, fsz_z);
            }
        }
        if (!ZSTD_isError(zr) && zr == mi.uncomp_len && memcmp(dec, "\x7f""ELF", 4) == 0) ok = 1;
    } else {
        if (gcl_lz4_decompress(comp_buf, mi.comp_len, dec, mi.uncomp_len) == 0 &&
            memcmp(dec, "\x7f""ELF", 4) == 0) ok = 1;
        else if (mi.comp_sz > 0 && mi.comp_sz < mi.comp_len &&
            gcl_lz4_decompress(comp_buf, mi.comp_sz, dec, mi.uncomp_len) == 0 &&
            memcmp(dec, "\x7f""ELF", 4) == 0) ok = 1;
    }
    if (ok) {
        (void)gcl_cuda_rs_mod_set_cubin((uint64_t)(uintptr_t)hmod, (uint64_t)(uintptr_t)dec, mi.uncomp_len, 1);
    } else {
        free(dec);
    }
    free((void *)(uintptr_t)mi.comp_buf_ptr);
    (void)gcl_cuda_rs_mod_clear_comp_buf((uint64_t)(uintptr_t)hmod);
}

static uint32_t gcl_cur_max_arch(void) {
    if (g_cur_dev >= 0 && g_cur_dev < g_ndevs && g_devs[g_cur_dev].cc_major >= 7) {
        return (uint32_t)(g_devs[g_cur_dev].cc_major * 10 + g_devs[g_cur_dev].cc_minor);
    }
    return 86U;
}
static const uint8_t *extract_cubin_from_fatbin(const uint8_t *fb, size_t *out_len, int *out_owned) {
    *out_owned = 0;
    if (!fb) return NULL;
    uint32_t fmt = gcl_cuda_rs_fatbin_detect(fb, 16U);
    if (fmt == 3U) {
        uint64_t target = 0ULL;
        if (!gcl_cuda_rs_fatbin_wrapper_target(fb, 16U, &target) || !target) return NULL;
        fb = (const uint8_t *)(uintptr_t)target;
        fmt = gcl_cuda_rs_fatbin_detect(fb, 16U);
    }
    if (fmt == 1U) {
        return fb;
    }
    gcl_rs_fatbin_hdr hdr;
    size_t span_len = (fmt == 2U) ? gcl_cuda_rs_fatbin_span_len(fb, 16U) : 0;
    if (fmt != 2U || !span_len || !gcl_cuda_rs_fatbin_parse_header(fb, span_len, &hdr)) {
        if (nlog_enabled()) {
            const uint32_t *w = (const uint32_t *)fb;
            fprintf(stderr, "[nvcuda] fatbin bad magic: %08x %08x %08x %08x\n", w[0], w[1], w[2], w[3]);
            fflush(stderr);
        }
        return NULL;
    }
    uint32_t max_arch = gcl_cur_max_arch();
    size_t total_len = (size_t)hdr.header_size + (size_t)hdr.fat_size;
    gcl_rs_fatbin_rec rec;
    if (!gcl_cuda_rs_fatbin_select_cubin(fb, total_len, max_arch, &rec)) {
        if (nlog_enabled()) {
            fprintf(stderr, "[nvcuda] fatbin no sm<=%u cubin (fsz=%llu hsz=%u)\n", max_arch, (unsigned long long)hdr.fat_size, hdr.header_size);
            fflush(stderr);
        }
        return NULL;
    }
    const uint8_t *payload = fb + rec.payload_offset;
    size_t best_psz = (size_t)rec.payload_size;
    size_t best_comp_sz = (size_t)rec.compressed_size;
    size_t best_uncomp = (size_t)rec.uncompressed_size;
    if (best_uncomp > 0 && !rec.has_elf_magic) {
        uint8_t *dec = (uint8_t *)malloc(best_uncomp);
        if (!dec) return NULL;
        if (rec.compression == 2U) {
            size_t csz = (best_comp_sz > 0 && best_comp_sz <= best_psz) ? best_comp_sz : best_psz;
            size_t zr = ZSTD_decompress(dec, best_uncomp, payload, csz);
            if (ZSTD_isError(zr)) {
                size_t fsz_z = ZSTD_findFrameCompressedSize(payload, best_psz);
                if (!ZSTD_isError(fsz_z) && fsz_z <= best_psz) {
                    zr = ZSTD_decompress(dec, best_uncomp, payload, fsz_z);
                }
            }
            if (!ZSTD_isError(zr) && zr == best_uncomp && memcmp(dec, "\x7f""ELF", 4) == 0) {
                *out_len = best_uncomp;
                *out_owned = 1;
                return dec;
            }
            if (nlog_enabled()) {
                fprintf(stderr, "[nvcuda] fatbin zstd fail arch=%u psz=%zu csz=%zu uncomp=%zu zr=0x%zx\n",
                        rec.arch, best_psz, csz, best_uncomp, zr);
                fflush(stderr);
            }
            free(dec);
            return NULL;
        }
        if (gcl_lz4_decompress(payload, best_psz, dec, best_uncomp) == 0 &&
            memcmp(dec, "\x7f""ELF", 4) == 0) {
            *out_len = best_uncomp;
            *out_owned = 1;
            return dec;
        }
        if (best_comp_sz > 0 && best_comp_sz < best_psz &&
            gcl_lz4_decompress(payload, best_comp_sz, dec, best_uncomp) == 0 &&
            memcmp(dec, "\x7f""ELF", 4) == 0) {
            *out_len = best_uncomp;
            *out_owned = 1;
            return dec;
        }
        if (nlog_enabled()) {
            fprintf(stderr, "[nvcuda] fatbin lz4 fail arch=%u psz=%zu uncomp=%zu\n", rec.arch, best_psz, best_uncomp);
            fflush(stderr);
        }
        free(dec);
        return NULL;
    }
    if (rec.has_elf_magic) {
        *out_len = best_psz;
        return payload;
    }
    return NULL;
}

/* ===== Core Driver API ===== */

DLLEXPORT int gclQueryTelemetry(int dev, uint64_t out[6]) {
    if (!out || dev < 0 || dev >= g_ndevs) return -1;
    uint64_t rep[8] = { 0 };
    if (drv_req_full(g_devs[dev].h, GCL6_OP_TELEMETRY, 0, 0, NULL, 0, rep) != 0) return -1;
    memcpy(out, &rep[2], 6 * sizeof(uint64_t));
    return 0;
}
DLLEXPORT int gclQueryPcieLink(int dev, uint32_t *gen, uint32_t *width) {
    if (dev < 0 || dev >= g_ndevs) return -1;
    uint64_t rep[8] = { 0 };
    if (drv_req_full(g_devs[dev].h, GCL6_OP_HW_STATUS, 9ULL, 0, NULL, 0, rep) != 0) return -1;
    if (gen) *gen = (uint32_t)(rep[2] & 0xFFFFFFFFU);
    if (width) *width = (uint32_t)(rep[3] & 0xFFFFFFFFU);
    return 0;
}
DLLEXPORT int gclRmControlEx(int dev, uint32_t cmd, void *params, uint32_t param_bytes, uint32_t *nv_status, uint32_t *out_len) {
    if (dev < 0 || dev >= g_ndevs) return -1;
    if (param_bytes > GCL6_RM_MAX_PARAMS || (param_bytes > 0U && !params)) return -2;
    uint64_t rep[8] = { 0 };
    if (drv_req_full(g_devs[dev].h, GCL6_OP_RM_CONTROL, (uint64_t)cmd, (uint64_t)param_bytes, params, param_bytes, rep) != 0) return -3;
    if (nv_status) *nv_status = (uint32_t)(rep[3] & 0xFFFFFFFFU);
    if (out_len) *out_len = (uint32_t)(rep[4] & 0xFFFFFFFFU);
    return (rep[2] == 1ULL) ? 0 : (int32_t)(uint32_t)(rep[3] >> 32);
}
DLLEXPORT int gclRmControl(int dev, uint32_t cmd, void *params, uint32_t param_bytes, uint32_t *nv_status) {
    return gclRmControlEx(dev, cmd, params, param_bytes, nv_status, NULL);
}
DLLEXPORT int gclQueryPciIds(int dev, uint32_t *pciDeviceId, uint32_t *pciSubsysId) {
    if (dev < 0 || dev >= g_ndevs) return -1;
    if (pciDeviceId) *pciDeviceId = g_devs[dev].pci_id;
    if (pciSubsysId) *pciSubsysId = 0U;
    return 0;
}

/* CUELF parameter records may describe both pointers and 64-bit scalars as
 * 8-byte CBANK values. Accept explicit symbol@ordinal annotations only.
 * An annotation identifies a pointer, never a particular host allocation. */
static char g_host_args[4096];
static int g_probe_device = -1;
static CUresult gcl_query_hw_pending_locked(int dev);
static int gcl_host_arg_selected(const char *name, unsigned ordinal) {
    size_t n = strlen(name);
    const char *s = g_host_args;
    while (*s) {
        const char *end = strchr(s,';');
        if (!end) end = s + strlen(s);
        if ((size_t)(end-s) >= n+2 && !memcmp(s,name,n) && s[n]=='@') {
            const char *p=s+n+1;
            unsigned v=0;
            while (p<end && *p>='0' && *p<='9' && v<256) v=v*10+(unsigned)(*p++-'0');
            if (p==end && v==ordinal && v<256) return 1;
        }
        if (!*end) break;
        s=end+1;
    }
    return 0;
}
static CUresult gcl_resolve_host_args(int dev, CUfunction fn, GCL6_LAUNCH_EX *ex);

/* KMDF publishes GclKmdf0..9 in arrival order. Select the physical
 * handle before INIT or HW_BOOT, so independent processes using different
 * boards never open or clean up the other board. CUDA ordinal becomes 0.
 * A launcher should verify the PCI address after each driver rebind. */
static int gcl_kmdf_index(const char *value) {
    if (!value) return -1;
    if (value[0] < '0' || value[0] > '9' || value[1]) return -2;
    return value[0] - '0';
}

DLLEXPORT CUresult cuInit(unsigned int Flags) {
    (void)Flags;
    if (nlog_enabled()) {
        fprintf(stderr, "[nvcuda] cuInit called\n");
        fflush(stderr);
    }
    ensure_cs();
    EnterCriticalSection(&g_cs);
    if (!g_inited) {
        gcl_cuda_rs_uva_clear();
        if (getenv("GCL6_AFTER_LOG")) g_after_glob = 1;
        const char *probe=getenv("GCL6_PROBE_DEVICE");
        if (probe && probe[0]>='0' && probe[0]<='9' && !probe[1]) g_probe_device=probe[0]-'0';
        DWORD host_n=GetEnvironmentVariableA("GCL6_HOST_POINTER_ARGS",g_host_args,sizeof(g_host_args));
        if (!host_n || host_n>=sizeof(g_host_args)) g_host_args[0]=0;
        const char *noboot = getenv("GCL6_NO_HW_BOOT");
        int selected = gcl_kmdf_index(getenv("GCL6_KMDF_INDEX"));
        if (selected == -2) {
            LeaveCriticalSection(&g_cs);
            return CUDA_ERROR_INVALID_DEVICE;
        }
        int end = selected < 0 ? 10 : selected + 1;
        for (int i = selected < 0 ? 0 : selected; i < end; i++) {
            char path[32];
            snprintf(path, sizeof(path), "\\\\.\\GclKmdf%d", i);
            HANDLE h = CreateFileA(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
            DWORD open_error = h == INVALID_HANDLE_VALUE ? GetLastError() : ERROR_SUCCESS;
            if (i == 0 && selected < 0 && (open_error == ERROR_FILE_NOT_FOUND || open_error == ERROR_PATH_NOT_FOUND)) {
                h = CreateFileA("\\\\.\\GclKmdf", GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
            }
            if (h == INVALID_HANDLE_VALUE) {
                if (selected < 0 && (open_error == ERROR_FILE_NOT_FOUND || open_error == ERROR_PATH_NOT_FOUND)) continue;
                NLOG("[nvcuda] cannot open KMDF device %d error=%lu\n",i,open_error);
                break;
            }
            gcl_drv_dev *dc = &g_devs[g_ndevs];
            memset(dc, 0, sizeof(*dc));
            dc->h = h;
            drv_req(h, GCL6_OP_INIT, 65536, 0, NULL, 0, NULL, NULL);
            if (!noboot || noboot[0] != '1') {
                uint64_t boot_rep[8] = { 0 };
                uint64_t boot_hdr[8] = { GCL6_MAGIC, GCL6_OP_HW_BOOT, 0, 0, 0, 0, 0, 0 };
                GCL6_REQ_PKT bpkt = { (uint64_t)(uintptr_t)boot_hdr, 64, 0, (uint64_t)(uintptr_t)boot_rep, 64, 0, 0, 0, 0 };
                DWORD br = 0;
                BOOL boot_ok = gcl_ioctl(h, IOCTL_GCL6_REQ, &bpkt, sizeof(bpkt), &bpkt, sizeof(bpkt), &br, NULL);
                DWORD boot_err = boot_ok ? ERROR_SUCCESS : GetLastError();
                dc->hw_ready = boot_ok && boot_rep[2];
                if (!dc->hw_ready) {
                    fprintf(stderr, "[nvcuda] KMDF index=%d boot ioctl=%d gle=%lu\n", i, (int)boot_ok, (unsigned long)boot_err);
                    fprintf(stderr, "[nvcuda] HW_BOOT fail ready=0 stage=%u rc=%d r4=0x%llx r5=0x%llx r6=0x%llx r7=0x%llx\n",
                            (uint32_t)(boot_rep[3] >> 32), (int32_t)(uint32_t)boot_rep[3],
                            (unsigned long long)boot_rep[4], (unsigned long long)boot_rep[5],
                            (unsigned long long)boot_rep[6], (unsigned long long)boot_rep[7]);
                    fflush(stderr);
                    if (selected >= 0) {
                        CloseHandle(h);
                        dc->h = NULL;
                        LeaveCriticalSection(&g_cs);
                        return CUDA_ERROR_NO_DEVICE;
                    }
                }
            }
            drv_req(h, GCL6_OP_MEM_INFO, 0, 0, NULL, 0, &dc->vram_bytes, NULL);
            {
                uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_HW_INFO, 0, 0, 0, 0, 0, 0 }, rep[8] = { 0 };
                GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
                DWORD ret = 0;
                if (gcl_ioctl(h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL)) {
                    dc->bar1_pa = rep[5];
                    dc->bar1_len = rep[6];
                    dc->bdf = rep[7];
                }
            }
            if (nlog_enabled()) {
                uint64_t hdr3[8] = { GCL6_MAGIC, GCL6_OP_HW_INFO, 3ULL, 0, 0, 0, 0, 0 }, rep3[8] = { 0 };
                GCL6_REQ_PKT pkt3 = { (uint64_t)(uintptr_t)hdr3, 64, 0, (uint64_t)(uintptr_t)rep3, 64, 0, 0, 0, 0 };
                DWORD ret3 = 0;
                if (gcl_ioctl(h, IOCTL_GCL6_REQ, &pkt3, sizeof(pkt3), &pkt3, sizeof(pkt3), &ret3, NULL)) {
                    fprintf(stderr, "[HW-INIT] dev=%d vram=(cnt=%llu,pg=%llu) big=(cnt=%llu,pg=%llu) free=(cnt=%llu,pg=%llu) pts=(big=%llu,usr=%llu,cb3=%llu) tags=(nxt=%llu,put=%llu,ce2n=%llu,ce2s=%llu)\n",
                            i,
                            (unsigned long long)(rep3[2] & 0xFFFFULL), (unsigned long long)(rep3[2] >> 16),
                            (unsigned long long)(rep3[3] & 0xFFFFULL), (unsigned long long)(rep3[3] >> 16),
                            (unsigned long long)(rep3[4] & 0xFFFFULL), (unsigned long long)(rep3[4] >> 16),
                            (unsigned long long)(rep3[5] & 0xFFFFFFULL), (unsigned long long)((rep3[5] >> 24) & 0xFFFFULL), (unsigned long long)(rep3[5] >> 40),
                            (unsigned long long)(uint32_t)rep3[6], (unsigned long long)(rep3[6] >> 32),
                            (unsigned long long)(uint32_t)rep3[7], (unsigned long long)(rep3[7] >> 32));
                    fflush(stderr);
                }
            }
            {
                uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_READ_BOOT0, 0, 0, 0, 0, 0, 0 }, rep[8] = { 0 };
                GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
                DWORD ret = 0;
                if (gcl_ioctl(h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL)) {
                    dc->boot0 = (uint32_t)rep[2];
                    dc->pci_id = (uint32_t)rep[3];
                    dc->sm_count = (int)(uint32_t)rep[4];
                    dc->l2_bytes = (int)(uint32_t)rep[5];
                    dc->bus_width = (int)(uint32_t)rep[6];
                }
                uint32_t chip = (dc->boot0 >> 20) & 0x1FFU;
                uint16_t vid = (uint16_t)(dc->pci_id & 0xFFFFU);
                uint16_t did = (uint16_t)((dc->pci_id >> 16) & 0xFFFFU);
                /* Compute capability & SM microarchitecture limits from PMC_BOOT_0 */
                gcl_rs_arch_profile ap = {0};
                gcl_cuda_rs_arch_profile_for_boot0(dc->boot0, &ap);
                dc->cc_major = ap.cc_major; dc->cc_minor = ap.cc_minor;
                dc->max_threads_per_sm = ap.max_threads_per_sm;
                dc->max_smem_per_sm = ap.max_smem_per_sm;
                dc->max_smem_optin = ap.max_smem_optin;
                dc->max_blocks_per_sm = ap.max_blocks_per_sm;
                int def_clk = 1700000, def_mclk = 9500000;
                gcl_cuda_rs_format_gpu_name(vid, did, (uint8_t *)dc->dev_name, sizeof(dc->dev_name), &def_clk, &def_mclk);
                dc->clk_khz = def_clk;
                dc->mclk_khz = def_mclk;
                if (dc->sm_count <= 0) dc->sm_count = 68;
                if (dc->l2_bytes <= 0) dc->l2_bytes = 4194304;
                if (dc->bus_width <= 0) dc->bus_width = 256;
                NLOG("[nvcuda] dev=%d '%s' boot0=0x%08x pci=%04x:%04x cc=%d.%d sm=%d l2=%dKiB bus=%dbit vram=%lluMiB\n",
                     g_ndevs, dc->dev_name, dc->boot0, vid, did, dc->cc_major, dc->cc_minor,
                     dc->sm_count, dc->l2_bytes / 1024, dc->bus_width,
                     (unsigned long long)(dc->vram_bytes >> 20));
            }
            /* Defer IOCTL_GCL6_MAP_DOORBELL to first GPU use so launcher/probe processes do not hold UmMapped. */
            if (!dc->dev_cs_init) {
                InitializeCriticalSection(&dc->dev_cs);
                dc->dev_cs_init = 1;
            }
            if (!dc->um_cs_init) {
                InitializeCriticalSection(&dc->um_cs);
                dc->um_cs_init = 1;
            }
            g_ndevs++;
        }
        /* Fallback: if no \\.\GclKmdf (gcl_kmdf.sys) device is present, discover live gcl_wddm.sys adapters via D3DKMTEscape */
        if (g_ndevs == 0) {
            GCL_WDDM_ADAPTER_DESC wddm_devs[GCL_MAX_DEVS];
            int nw = gcl_wddm_transport_enum(wddm_devs, GCL_MAX_DEVS);
            for (int wi = 0; wi < nw && g_ndevs < GCL_MAX_DEVS; wi++) {
                const GCL_WDDM_ADAPTER_DESC *wd = &wddm_devs[wi];
                if (selected >= 0 && wi != selected) {
                    gcl_wddm_transport_close(wd->hAdapter);
                    continue;
                }
                gcl_drv_dev *dc = &g_devs[g_ndevs];
                memset(dc, 0, sizeof(*dc));
                dc->h = gcl_wddm_make_synth_handle(wd->hAdapter);
                dc->is_wddm = 1;
                (void)drv_req(dc->h, GCL6_OP_INIT, 65536, 0, NULL, 0, NULL, NULL);
                dc->wddm_adapter = wd->hAdapter;
                dc->wddm_luid = wd->luid;
                dc->hw_ready = wd->hw_ready;
                {
                    uint64_t hw_st = 0ULL;
                    if (drv_req(dc->h, GCL6_OP_HW_STATUS, 0ULL, 0ULL, NULL, 0, &hw_st, NULL) == 0) {
                        dc->ce2_ready = ((hw_st & 4ULL) != 0ULL) ? 1 : 0;
                        if (hw_st & 1ULL) dc->hw_ready = 1ULL;
                    }
                }
                dc->vram_bytes = wd->vram_bytes;
                dc->bar1_pa = wd->bar1_phys;
                dc->bar1_len = wd->bar1_len;
                dc->bdf = ((uint64_t)(wd->pci_domain & 0xFFFFU) << 16) |
                          ((uint64_t)(wd->pci_bus & 0xFFU) << 8) |
                          ((uint64_t)(wd->pci_dev & 0x1FU) << 3) |
                          ((uint64_t)(wd->pci_func & 0x7U));
                dc->boot0 = wd->boot0;
                dc->pci_id = ((uint32_t)wd->device_id << 16) | (uint32_t)wd->vendor_id;
                gcl_rs_arch_profile ap = {0};
                gcl_cuda_rs_arch_profile_for_boot0(dc->boot0, &ap);
                dc->cc_major = (ap.cc_major > 0) ? ap.cc_major : 8;
                dc->cc_minor = (ap.cc_major > 0) ? ap.cc_minor : 6;
                dc->max_threads_per_sm = (ap.max_threads_per_sm > 0) ? ap.max_threads_per_sm : 1536;
                dc->max_smem_per_sm = (ap.max_smem_per_sm > 0) ? ap.max_smem_per_sm : 102400;
                dc->max_smem_optin = (ap.max_smem_optin > 0) ? ap.max_smem_optin : 101376;
                dc->max_blocks_per_sm = (ap.max_blocks_per_sm > 0) ? ap.max_blocks_per_sm : 16;
                int def_clk = 1700000, def_mclk = 9500000;
                gcl_cuda_rs_format_gpu_name(
                    wd->vendor_id, wd->device_id,
                    (uint8_t *)dc->dev_name, sizeof(dc->dev_name),
                    &def_clk, &def_mclk);
                dc->clk_khz = (def_clk > 0) ? def_clk : 1700000;
                dc->mclk_khz = (def_mclk > 0) ? def_mclk : 9500000;
                switch (wd->device_id) {
                case 0x2204U: /* RTX 3090 */
                case 0x2203U: /* RTX 3090 Ti */
                    dc->sm_count = 82;
                    dc->l2_bytes = 6291456;
                    dc->bus_width = 384;
                    break;
                case 0x2206U: /* RTX 3080 */
                case 0x2216U: /* RTX 3080 LHR */
                    dc->sm_count = 68;
                    dc->l2_bytes = 5242880;
                    dc->bus_width = 320;
                    break;
                case 0x2208U: /* RTX 3080 Ti */
                    dc->sm_count = 80;
                    dc->l2_bytes = 6291456;
                    dc->bus_width = 384;
                    break;
                case 0x2684U: /* RTX 4090 */
                    dc->sm_count = 128;
                    dc->l2_bytes = 75497472;
                    dc->bus_width = 384;
                    break;
                case 0x2B85U: /* RTX 5090 */
                    dc->sm_count = 170;
                    dc->l2_bytes = 100663296;
                    dc->bus_width = 512;
                    break;
                default:
                    dc->sm_count = 68;
                    dc->l2_bytes = 4194304;
                    dc->bus_width = 256;
                    break;
                }
                if (dc->sm_count < 16) dc->sm_count = 16;
                if (dc->bus_width < 128) dc->bus_width = 128;
                if (dc->l2_bytes < 2097152) dc->l2_bytes = 2097152;
                if (!dc->dev_cs_init) {
                    InitializeCriticalSection(&dc->dev_cs);
                    dc->dev_cs_init = 1;
                }
                if (!dc->um_cs_init) {
                    InitializeCriticalSection(&dc->um_cs);
                    dc->um_cs_init = 1;
                }
                NLOG("[nvcuda] wddm dev=%d '%s' boot0=0x%08x pci=%04x:%04x bdf=%u:%u.%u luid=0x%016llx cc=%d.%d sm=%d bus=%d l2=%dKiB vram=%lluMiB\n",
                     g_ndevs, dc->dev_name, dc->boot0, wd->vendor_id, wd->device_id,
                     wd->pci_bus, wd->pci_dev, wd->pci_func,
                     (unsigned long long)dc->wddm_luid,
                     dc->cc_major, dc->cc_minor,
                     dc->sm_count, dc->bus_width, dc->l2_bytes / 1024,
                     (unsigned long long)(dc->vram_bytes >> 20));
                gcl_nvcuda_redir_log(
                    "cuInit wddm dev=%d '%s' pci=%04x:%04x bdf=%04x:%02x:%02x.%u luid=0x%016llx cc=%d.%d sm=%d bus=%d l2=%d clk=%d mclk=%d vram=%lluMiB",
                    g_ndevs, dc->dev_name, wd->vendor_id, wd->device_id,
                    wd->pci_domain, wd->pci_bus, wd->pci_dev, wd->pci_func,
                    (unsigned long long)dc->wddm_luid,
                    dc->cc_major, dc->cc_minor,
                    dc->sm_count, dc->bus_width, dc->l2_bytes,
                    dc->clk_khz, dc->mclk_khz,
                    (unsigned long long)(dc->vram_bytes >> 20));
                g_ndevs++;
            }
        }
        /* Opt-in offline mock WDDM device ONLY when no live KMDF/WDDM device is bound and GCL6_MOCK_WDDM=1 */
        if (g_ndevs == 0) {
            char mw[8] = {0};
            DWORD mw_len = GetEnvironmentVariableA("GCL6_MOCK_WDDM", mw, sizeof(mw));
            if (mw_len > 0 && mw[0] == '1') {
                gcl_drv_dev *dc = &g_devs[0];
                memset(dc, 0, sizeof(*dc));
                dc->h = GCL_MOCK_WDDM_HANDLE;
                dc->is_wddm = 1;
                dc->ce2_ready = 1;
                dc->wddm_luid = 0x4743000001000001ULL;
                dc->hw_ready = 1ULL;
                dc->vram_bytes = 24ULL << 30;
                dc->bar1_len = 256ULL << 20;
                dc->bdf = 0x0100ULL;
                dc->boot0 = 0x172000A1U;
                dc->pci_id = 0x220410DEU;
                dc->cc_major = 8;
                dc->cc_minor = 6;
                dc->max_threads_per_sm = 1536;
                dc->max_smem_per_sm = 102400;
                dc->max_smem_optin = 101376;
                dc->max_blocks_per_sm = 16;
                dc->sm_count = 82;
                dc->l2_bytes = 6291456;
                dc->bus_width = 384;
                dc->clk_khz = 1695000;
                dc->mclk_khz = 9751000;
                snprintf(dc->dev_name, sizeof(dc->dev_name), "NVIDIA GeForce RTX 3090 (GCL6 Mock WDDM)");
                InitializeCriticalSection(&dc->dev_cs);
                dc->dev_cs_init = 1;
                InitializeCriticalSection(&dc->um_cs);
                dc->um_cs_init = 1;
                g_ndevs = 1;
            }
        }
        g_inited = g_ndevs > 0;
    }
    LeaveCriticalSection(&g_cs);
    CUresult cu_rc = g_ndevs > 0 ? CUDA_SUCCESS : CUDA_ERROR_NO_DEVICE;
    gcl_nvcuda_redir_log("cuInit(flags=0x%x) -> rc=%d ndevs=%d", Flags, (int)cu_rc, g_ndevs);
    return cu_rc;
}

DLLEXPORT CUresult cuDriverGetVersion(int *driverVersion) {
    if (!driverVersion) return CUDA_ERROR_INVALID_VALUE;
    *driverVersion = GCL_CUDA_DRIVER_VERSION;
    ALOG("[after] cuDriverGetVersion -> %d\n", GCL_CUDA_DRIVER_VERSION);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetCount(int *count) {
    if (!count) return CUDA_ERROR_INVALID_VALUE;
    if (!g_inited) {
        CUresult rc = cuInit(0);
        if (rc != CUDA_SUCCESS) {
            gcl_nvcuda_redir_log("cuDeviceGetCount -> rc=%d", (int)rc);
            return rc;
        }
    }
    *count = g_ndevs;
    NLOG("[nvcuda] cuDeviceGetCount -> %d\n", *count);
    gcl_nvcuda_redir_log("cuDeviceGetCount -> rc=0 count=%d", *count);
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuDeviceGet(CUdevice *device, int ordinal) {
    if (!device) return CUDA_ERROR_INVALID_VALUE;
    if (!g_inited) {
        CUresult rc = cuInit(0);
        if (rc != CUDA_SUCCESS) return rc;
    }
    if (ordinal < 0 || ordinal >= g_ndevs) return CUDA_ERROR_INVALID_DEVICE;
    *device = ordinal;
    NLOG("[nvcuda] cuDeviceGet(%d)\n", ordinal);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetName(char *name, int len, CUdevice dev) {
    if (!name || len <= 0 || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    snprintf(name, (size_t)len, "%s", g_devs[dev].dev_name[0] ? g_devs[dev].dev_name : "NVIDIA GPU");
    ALOG("[after] cuDeviceGetName(%d)\n", dev);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceTotalMem_v2(size_t *bytes, CUdevice dev) {
    if (!bytes || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    *bytes = (size_t)g_devs[dev].vram_bytes;
    ALOG("[after] cuDeviceTotalMem(%d) -> %zu\n", dev, *bytes);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceTotalMem(size_t *bytes, CUdevice dev) { return cuDeviceTotalMem_v2(bytes, dev); }
DLLEXPORT CUresult cuDeviceComputeCapability(int *major, int *minor, CUdevice dev) {
    if (dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    if (major) *major = g_devs[dev].cc_major;
    if (minor) *minor = g_devs[dev].cc_minor;
    ALOG("[after] cuDeviceComputeCapability(%d) -> %d.%d\n", dev, g_devs[dev].cc_major, g_devs[dev].cc_minor);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetAttribute(int *pi, int attrib, CUdevice dev) {
    static volatile LONG g_attr_redir_cnt = 0;
    if (!pi || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    ALOG("[after] cuDeviceGetAttribute(dev=%d, attr=%d)\n", dev, attrib);
    const gcl_drv_dev *d = &g_devs[dev];
    gcl_rs_dev_attr_info info = {
        d->clk_khz, d->mclk_khz, d->sm_count, d->bus_width, d->l2_bytes,
        d->max_threads_per_sm, d->max_smem_per_sm, d->max_smem_optin, d->max_blocks_per_sm,
        d->cc_major, d->cc_minor, (uint32_t)d->bdf
    };
    *pi = gcl_cuda_rs_device_get_attribute(&info, attrib);
    if (attrib == 50 /* CU_DEVICE_ATTRIBUTE_PCI_DOMAIN_ID */) {
        *pi = (int)((d->bdf >> 16) & 0xFFFFU);
    }
    if (InterlockedIncrement(&g_attr_redir_cnt) <= 20) {
        gcl_nvcuda_redir_log("cuDeviceGetAttribute(dev=%d, attr=%d) -> %d", dev, attrib, *pi);
    }
    ALOG("[after] attr(%d) -> %d\n", attrib, *pi);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetPCIBusId(char *pciBusId, int len, CUdevice dev) {
    if (!pciBusId || len <= 0 || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    gcl_cuda_rs_format_pci_bus_id((uint32_t)g_devs[dev].bdf, (uint8_t *)pciBusId, (size_t)len);
    NLOG("[nvcuda] cuDeviceGetPCIBusId(%d) -> '%s'\n", dev, pciBusId);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetUuid(uint8_t *uuid, CUdevice dev) {
    if (!uuid || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    memset(uuid, 0, 16);
    memcpy(uuid, "GCL6WIN-", 8);
    /* GCL6 slot identity, PCI domain 0. KMDF indices and CUDA ordinals
       can change across rebinds and single-board enumeration. */
    uint32_t bdf = (uint32_t)g_devs[dev].bdf;
    uuid[14] = (uint8_t)(bdf >> 8);
    uuid[15] = (uint8_t)bdf;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetUuid_v2(uint8_t *uuid, CUdevice dev) { return cuDeviceGetUuid(uuid, dev); }
DLLEXPORT CUresult cuDevicePrimaryCtxRetain(CUcontext *pctx, CUdevice dev) {
    if (!pctx) return CUDA_ERROR_INVALID_VALUE;
    CUresult rc = (CUresult)gcl_cuda_rs_pctx_retain(dev, g_ndevs, NULL);
    if (rc != CUDA_SUCCESS) return rc;
    void *ec = get_et_primary_ctx(dev);
    *pctx = ec ? (CUcontext)ec : (CUcontext)&g_devs[dev].ctx_marker;
    NLOG("[nvcuda] cuDevicePrimaryCtxRetain(dev=%d) -> %p\n", dev, *pctx);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDevicePrimaryCtxRelease(CUdevice dev) {
    return (CUresult)gcl_cuda_rs_pctx_release(dev, g_ndevs, NULL, NULL);
}
DLLEXPORT CUresult cuDevicePrimaryCtxReset(CUdevice dev) {
    CUresult rc = (CUresult)gcl_cuda_rs_pctx_reset(dev, g_ndevs);
    if (rc == CUDA_SUCCESS) gcl_vram_cache_drain_dev(dev);
    return rc;
}
DLLEXPORT CUresult cuDevicePrimaryCtxSetFlags(CUdevice dev, unsigned int flags) {
    return (CUresult)gcl_cuda_rs_pctx_set_flags(dev, g_ndevs, flags);
}
DLLEXPORT CUresult cuDevicePrimaryCtxGetState(CUdevice dev, unsigned int *flags, int *active) {
    return (CUresult)gcl_cuda_rs_pctx_get_state(dev, g_ndevs, flags, active);
}
DLLEXPORT CUresult cuCtxCreate_v2(CUcontext *pctx, unsigned int flags, CUdevice dev) {
    (void)flags;
    CUresult r = cuDevicePrimaryCtxRetain(pctx, dev);
    if (r == CUDA_SUCCESS) g_cur_dev = dev;
    return r;
}
DLLEXPORT CUresult cuCtxCreate_v3(CUcontext *pctx, void *params, int nparams, unsigned int flags, CUdevice dev) {
    (void)params; (void)nparams; (void)flags;
    CUresult r = cuDevicePrimaryCtxRetain(pctx, dev);
    if (r == CUDA_SUCCESS) g_cur_dev = dev;
    return r;
}
static void gcl_peer_unmap_one(int target_dev, uint64_t va, size_t len, int defer_tlb);
static void gcl_peer_flush_tlb(int target_dev);
DLLEXPORT CUresult cuCtxDestroy_v2(CUcontext ctx) {
    int dev = ctx ? ctx_to_dev(ctx) : g_cur_dev;
    if (dev >= 0 && dev < g_ndevs) {
        uint64_t flush_mask = 0ULL;
        EnterCriticalSection(&g_cs);
        g_devs[dev].peer_enabled_mask = 0ULL;
        for (int d = 0; d < g_ndevs && d < 64; d++) {
            g_devs[d].peer_enabled_mask &= ~(1ULL << dev);
        }
        for (;;) {
            int found_target = -1, found_owner = -1;
            uint64_t found_va = 0ULL;
            size_t found_len = 0;
            for (int i = 0; i < GCL_MAX_BUFS; i++) {
                gcl_drv_buf *b = &g_bufs[i];
                if (!b->used || !b->peer_mapped_mask) continue;
                if (b->dev == dev) {
                    for (int td = 0; td < g_ndevs && td < 64; td++) {
                        if (b->peer_mapped_mask & (1ULL << td)) {
                            b->peer_mapped_mask &= ~(1ULL << td);
                            found_target = td;
                            found_owner = dev;
                            found_va = b->va;
                            found_len = b->len;
                            break;
                        }
                    }
                    if (found_target >= 0) break;
                } else if (b->peer_mapped_mask & (1ULL << dev)) {
                    b->peer_mapped_mask &= ~(1ULL << dev);
                    found_target = dev;
                    found_owner = b->dev;
                    found_va = b->va;
                    found_len = b->len;
                    break;
                }
            }
            if (found_target < 0) break;
            LeaveCriticalSection(&g_cs);
            gcl_peer_unmap_one(found_target, found_va, found_len, 1);
            if (found_owner >= 0 && found_owner < g_ndevs) {
                InterlockedDecrement(&g_devs[found_owner].peer_imported_count);
            }
            flush_mask |= (1ULL << found_target);
            EnterCriticalSection(&g_cs);
        }
        gcl_cuda_rs_vmm_mgr_clear_peer_dev(dev);
        LeaveCriticalSection(&g_cs);
        for (int d = 0; d < g_ndevs && d < 64; d++) {
            if (flush_mask & (1ULL << d)) gcl_peer_flush_tlb(d);
        }
        gcl_vram_cache_drain_dev(dev);
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxGetCurrent(CUcontext *pctx) {
    if (!pctx) return CUDA_ERROR_INVALID_VALUE;
    if (g_ndevs > 0 && g_cur_dev >= 0 && g_cur_dev < g_ndevs) {
        void *ec = get_et_primary_ctx(g_cur_dev);
        *pctx = ec ? (CUcontext)ec : (CUcontext)&g_devs[g_cur_dev].ctx_marker;
    } else {
        *pctx = NULL;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxSetCurrent(CUcontext ctx) {
    if (!ctx) return CUDA_SUCCESS;
    for (int i = 0; i < g_ndevs; i++) {
        if (ctx == &g_devs[i].ctx_marker || (g_et_primary_ctx[i] && ctx == g_et_primary_ctx[i])) {
            g_cur_dev = i;
            return CUDA_SUCCESS;
        }
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxPushCurrent_v2(CUcontext ctx) {
    if (g_ctx_sp < 64) g_ctx_stack[g_ctx_sp++] = g_cur_dev;
    return cuCtxSetCurrent(ctx);
}
DLLEXPORT CUresult cuCtxPopCurrent_v2(CUcontext *pctx) {
    CUcontext dummy = NULL;
    CUresult r = cuCtxGetCurrent(pctx ? pctx : &dummy);
    if (g_ctx_sp > 0) g_cur_dev = g_ctx_stack[--g_ctx_sp];
    return r;
}
DLLEXPORT CUresult cuCtxGetDevice(CUdevice *dev) {
    if (!dev) return CUDA_ERROR_INVALID_VALUE;
    *dev = g_cur_dev;
    ALOG("[after] cuCtxGetDevice -> %d\n", *dev);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxGetApiVersion(CUcontext ctx, unsigned int *version) {
    (void)ctx;
    if (version) *version = 3020;
    return CUDA_SUCCESS;
}
static volatile LONG g_default_host_pending = 0;
static void gcl_wait_host_pending(volatile LONG *p) {
    uint32_t sp = 0U;
    while (InterlockedCompareExchange(p, 0, 0) > 0) {
        if (++sp < 4096U) _mm_pause();
        else if (sp < 8192U) Sleep(0);
        else Sleep(1);
    }
}
DLLEXPORT CUresult cuCtxSynchronize(void) {
    if (g_ndevs > 0 && g_cur_dev >= 0 && g_cur_dev < g_ndevs && g_devs[g_cur_dev].sticky_err)
        return (CUresult)g_devs[g_cur_dev].sticky_err;
    g_sync_why = "ctx_sync";
    CUresult r = flush_all_batches();
    gcl_wait_host_pending(&g_default_host_pending);
    if (r == CUDA_SUCCESS && g_ndevs > 0 && g_cur_dev >= 0 && g_cur_dev < g_ndevs && g_devs[g_cur_dev].sticky_err)
        return (CUresult)g_devs[g_cur_dev].sticky_err;
    return r;
}
static void gcl_init_dev_limits(gcl_drv_dev *dc) {
    if (dc->limits_init) return;
    dc->limits_init = 1;
    dc->limits[0] = 1024;    /* CU_LIMIT_STACK_SIZE */
    dc->limits[1] = 1048576; /* CU_LIMIT_PRINTF_FIFO_SIZE */
    dc->limits[2] = 8388608; /* CU_LIMIT_MALLOC_HEAP_SIZE */
    dc->limits[3] = 2;       /* CU_LIMIT_DEV_RUNTIME_SYNC_DEPTH */
    dc->limits[4] = 2048;    /* CU_LIMIT_DEV_RUNTIME_PENDING_LAUNCH_COUNT */
    dc->limits[5] = 128;     /* CU_LIMIT_MAX_L2_FETCH_GRANULARITY */
    dc->limits[6] = 0;       /* CU_LIMIT_PERSISTING_L2_CACHE_SIZE */
}
DLLEXPORT CUresult cuCtxGetLimit(size_t *pvalue, int limit) {
    if (!pvalue || limit < 0 || limit >= 16 || !g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_dev *dc = &g_devs[g_cur_dev];
    gcl_init_dev_limits(dc);
    *pvalue = dc->limits[limit];
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxSetLimit(int limit, size_t value) {
    if (limit < 0 || limit >= 16 || !g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_dev *dc = &g_devs[g_cur_dev];
    gcl_init_dev_limits(dc);
    if (limit == 6 /* CU_LIMIT_PERSISTING_L2_CACHE_SIZE */) {
        if (qpc_prof_on()) {
            InterlockedIncrement64(&g_qp_l2p_cnt);
            if ((LONG64)value > g_qp_l2p_max) g_qp_l2p_max = (LONG64)value;
        }
        if (dc->l2_bytes > 0) {
            size_t max_p = (size_t)dc->l2_bytes / 2U;
            if (value > max_p) return CUDA_ERROR_INVALID_VALUE;
        }
    }
    dc->limits[limit] = value;
    return CUDA_SUCCESS;
}

/* ===== Memory API ===== */
static size_t gcl_vram_cache_drain_dev_locked(int dev) {
    if (dev < 0 || dev >= g_ndevs) return 0U;
    gcl_drv_dev *dc = &g_devs[dev];
    uint32_t ids[128];
    size_t total = 0U, n;
    int synced = 0;
    while ((n = gcl_cuda_rs_vram_cache_drain_dev((uint32_t)dev, ids, 128U)) > 0U) {
        if (dc->h != INVALID_HANDLE_VALUE && dc->h != NULL) {
            if (!synced) {
                if (dc->nbatch) flush_dev_batch(dev);
                if (dc->hw_pending) sync_dev_hw(dev);
                synced = 1;
            }
            for (size_t k = 0U; k < n; k++) {
                drv_req(dc->h, GCL6_OP_FREE, ids[k], 0, NULL, 0, NULL, NULL);
            }
            dc->um_dirty = 1;
        }
        total += n;
    }
    return total;
}

static size_t gcl_vram_cache_drain_dev(int dev) {
    if (dev < 0 || dev >= g_ndevs) return 0U;
    gcl_drv_dev *dc = &g_devs[dev];
    int use_cs = dc->dev_cs_init;
    if (use_cs) EnterCriticalSection(&dc->dev_cs);
    size_t drained = gcl_vram_cache_drain_dev_locked(dev);
    if (use_cs) LeaveCriticalSection(&dc->dev_cs);
    return drained;
}

static void gcl_vram_cache_drain_all_detach(int process_terminating) {
    uint32_t ids[128];
    for (int d = 0; d < g_ndevs && d < 16; d++) {
        if (!process_terminating) {
            (void)gcl_vram_cache_drain_dev(d);
        } else {
            while (gcl_cuda_rs_vram_cache_drain_dev((uint32_t)d, ids, 128U) > 0U) {}
        }
    }
}

DLLEXPORT CUresult cuMemGetInfo_v2(size_t *freeB, size_t *totalB) {
    uint64_t tot = 0, fre = 0;
    if (!g_ndevs) return CUDA_ERROR_NO_DEVICE;
    if (drv_req(g_devs[g_cur_dev].h, GCL6_OP_MEM_INFO, 0, 0, NULL, 0, &tot, &fre) != 0) return CUDA_ERROR_UNKNOWN;
    {
        const uint64_t cached = gcl_cuda_rs_vram_cache_cached_bytes((uint32_t)g_cur_dev);
        if (cached > 0ULL) {
            if (fre <= tot && cached <= tot - fre) fre += cached;
            else if (fre < tot) fre = tot;
        }
        const uint64_t headroom = gcl_cuda_rs_mem_info_headroom(tot);
        if (fre > headroom + (128ULL << 20)) fre -= headroom;
    }
    if (freeB) *freeB = (size_t)fre;
    if (totalB) *totalB = (size_t)tot;
    NLOG("[nvcuda] cuMemGetInfo -> free=%llu total=%llu\n", (unsigned long long)fre, (unsigned long long)tot);
    return CUDA_SUCCESS;
}
static int mlog_on(void) {
    static int g_m = -1;
    if (g_m < 0) { const char *v = getenv("GCL6_MILESTONE"); g_m = (v && v[0] && v[0] != '0') ? 1 : 0; }
    return g_m;
}
#define MLOG(...) do { if (mlog_on()) { fprintf(stderr, "[%llu] ", (unsigned long long)GetTickCount64()); fprintf(stderr, __VA_ARGS__); fflush(stderr); } } while (0)
static void ensure_um_doorbell(int dev) {
    if (dev < 0 || dev >= g_ndevs) return;
    gcl_drv_dev *dc = &g_devs[dev];
    if (dc->is_wddm || dc->um_ready || !dc->hw_ready || getenv("GCL6_NO_UM_DOORBELL")) return;
    static volatile LONG g_um_tries[GCL_MAX_DEVS] = {0};
    if (InterlockedCompareExchange(&g_um_tries[dev], 0, 0) >= 3) return;
    int use_dev_cs = dc->dev_cs_init;
    if (use_dev_cs) EnterCriticalSection(&dc->dev_cs);
    if (!dc->um_ready && dc->hw_ready && g_um_tries[dev] < 3) {
        InterlockedIncrement(&g_um_tries[dev]);
        DWORD um_ret = 0;
        if (gcl_ioctl(dc->h, IOCTL_GCL6_MAP_DOORBELL, NULL, 0,
                      &dc->um, sizeof(dc->um), &um_ret, NULL) &&
            dc->um.magic == GCL6_MAGIC && dc->um.status == 1U) {
            ++dc->um_epoch;
            dc->um_ready = 1;
            NLOG("[nvcuda] dev=%d zero-syscall UM doorbell ready rl=%u\n", dev, dc->um.runlist);
        } else {
            fprintf(stderr, "[nvcuda] dev=%d MAP_DOORBELL FAIL gle=%lu magic=0x%llx st=%u\n",
                    dev, (unsigned long)GetLastError(), (unsigned long long)dc->um.magic, dc->um.status);
            fflush(stderr);
        }
    }
    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs);
}
static int gcl_zero_small_alloc_on(void) {
    static int g_z = -1;
    if (g_z < 0) {
        const char *v = getenv("GCL6_NO_ZERO_ALLOC");
        g_z = (v && v[0] && v[0] != '0') ? 0 : 1;
    }
    return g_z;
}
static void gcl_ensure_bar1_win(int dev) {
    if (dev < 0 || dev >= g_ndevs) return;
    if (g_devs[dev].bar1_win_queried || g_devs[dev].h == INVALID_HANDLE_VALUE) return;
    ensure_um_doorbell(dev);
    uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_HW_INFO, 1ULL, 0, 0, 0, 0, 0 }, rep[8] = { 0 };
    GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
    DWORD ret = 0;
    g_devs[dev].bar1_win_queried = 1;
    if (gcl_ioctl(g_devs[dev].h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL) && rep[5] == 1ULL) {
        g_devs[dev].bar1_mapped_base = rep[2];
        g_devs[dev].bar1_mapped_bytes = rep[3];
        NLOG("[nvcuda] dev%d BAR1 window: vram_pa=0x%llx len=%llu MiB root=0x%llx diag=0x%llx\n",
             dev, (unsigned long long)rep[2], (unsigned long long)(rep[3] >> 20),
             (unsigned long long)rep[4], (unsigned long long)rep[6]);
    } else {
        NLOG("[nvcuda] dev%d BAR1 window inactive: active=%llu diag=0x%llx\n",
             dev, (unsigned long long)rep[5], (unsigned long long)rep[6]);
    }
}

static int gcl_peer_import_one(int owner_dev, int target_dev, uint64_t va, uint64_t vram_pa, size_t len, int defer_tlb) {
    if (owner_dev == target_dev || owner_dev < 0 || target_dev < 0 || owner_dev >= g_ndevs || target_dev >= g_ndevs) return 0;
    if (!va || !vram_pa || !len) return 0;
    gcl_ensure_bar1_win(owner_dev);
    uint64_t bm_base = g_devs[owner_dev].bar1_mapped_base;
    uint64_t bm_len = g_devs[owner_dev].bar1_mapped_bytes;
    uint64_t bar1_pa = g_devs[owner_dev].bar1_pa;
    uint64_t peer_pa = 0ULL;
    uint32_t src_slot = (uint32_t)((unsigned)owner_dev % GCL_VA_PARTITIONS);
    uint32_t dst_slot = (uint32_t)((unsigned)target_dev % GCL_VA_PARTITIONS);
    if (!gcl_cuda_rs_peer_import_offset(vram_pa, (uint64_t)len, bar1_pa, bm_base, bm_len, src_slot, dst_slot, &peer_pa)) {
        return 0;
    }
    ensure_um_doorbell(target_dev);
    uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_MAP_PEER_BAR1, peer_pa, (uint64_t)len, va, defer_tlb ? 1ULL : 0ULL, 0, 0 }, rep[8] = { 0 };
    GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
    DWORD ret = 0;
    if (gcl_ioctl(g_devs[target_dev].h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL) && rep[2] == va) {
        return 1;
    }
    return 0;
}

static void gcl_peer_unmap_one(int target_dev, uint64_t va, size_t len, int defer_tlb) {
    if (target_dev < 0 || target_dev >= g_ndevs || g_devs[target_dev].h == INVALID_HANDLE_VALUE || !va || !len) return;
    uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_MAP_PEER_BAR1, 0ULL, (uint64_t)len, va, defer_tlb ? 1ULL : 0ULL, 0, 0 }, rep[8] = { 0 };
    GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
    DWORD ret = 0;
    gcl_ioctl(g_devs[target_dev].h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL);
}

static void gcl_peer_flush_tlb(int target_dev) {
    if (target_dev < 0 || target_dev >= g_ndevs || g_devs[target_dev].h == INVALID_HANDLE_VALUE) return;
    uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_MAP_PEER_BAR1, 0ULL, 0ULL, 0ULL, 2ULL, 0, 0 }, rep[8] = { 0 };
    GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
    DWORD ret = 0;
    gcl_ioctl(g_devs[target_dev].h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL);
}

static void gcl_peer_import_new_buf(int owner_dev, int buf_idx, uint64_t va, uint64_t vram_pa, size_t len) {
    uint64_t mapped_mask = 0ULL;
    for (int d = 0; d < g_ndevs && d < 64; d++) {
        if (d == owner_dev) continue;
        if (g_devs[d].peer_enabled_mask & (1ULL << owner_dev)) {
            if (gcl_peer_import_one(owner_dev, d, va, vram_pa, len, 0)) {
                mapped_mask |= (1ULL << d);
            } else if (len < (4ULL << 20)) {
                static volatile LONG warned = 0;
                if (InterlockedIncrement(&warned) <= 8) {
                    NLOG("[nvcuda] peer import miss: dev%d buf va=0x%llx pa=0x%llx len=%zu outside dev%d BAR1 window [0x%llx..+0x%llx]\n",
                         owner_dev, (unsigned long long)va, (unsigned long long)vram_pa, len, owner_dev,
                         (unsigned long long)g_devs[owner_dev].bar1_mapped_base, (unsigned long long)g_devs[owner_dev].bar1_mapped_bytes);
                }
            }
        }
    }
    if (mapped_mask) {
        EnterCriticalSection(&g_cs);
        if (g_bufs[buf_idx].used && g_bufs[buf_idx].va == va) {
            uint64_t newly_mapped = mapped_mask & ~g_bufs[buf_idx].peer_mapped_mask;
            g_bufs[buf_idx].peer_mapped_mask |= mapped_mask;
            for (int d = 0; d < g_ndevs && d < 64; d++) {
                if (newly_mapped & (1ULL << d)) {
                    InterlockedIncrement(&g_devs[owner_dev].peer_imported_count);
                }
            }
        }
        LeaveCriticalSection(&g_cs);
    }
}

static CUresult gcl_memset_gr_async(CUdeviceptr dstDevice, uint32_t pat32, size_t bytes, CUstream st);

DLLEXPORT CUresult cuMemAlloc_v2(CUdeviceptr *dptr, size_t bytesize) {
    if (!dptr || !g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    ensure_um_doorbell(g_cur_dev);
    gcl_ensure_bar1_win(g_cur_dev);
    if (!bytesize) bytesize = 16;
    size_t alloc_bytes = (bytesize + 15) & ~(size_t)15;
    size_t buf_len = alloc_bytes;
    uint64_t alloc_rep[8] = { 0 };
    uint64_t bid = 0, va = 0, vram_pa = 0;
    int from_cache = 0;
    EnterCriticalSection(&g_cs);
    int alloc_dev = g_cur_dev;
    gcl_drv_dev *alloc_dc = &g_devs[alloc_dev];
    HANDLE h = alloc_dc->h;
    int alloc_dev_cs = alloc_dc->dev_cs_init;
    if (!(gcl_env_flags() & GCL_ENV_NO_VRAM_CACHE) &&
        alloc_bytes <= (size_t)GCL_VRAM_CACHE_MAX_ENTRY_BYTES) {
        uint64_t slack = (uint64_t)alloc_bytes / 4ULL;
        if (slack < 65536ULL) slack = 65536ULL;
        uint64_t max_size = (uint64_t)alloc_bytes + slack;
        if (max_size > GCL_VRAM_CACHE_MAX_ENTRY_BYTES) max_size = GCL_VRAM_CACHE_MAX_ENTRY_BYTES;
        uint32_t c_bid = 0;
        uint64_t c_va = 0, c_pa = 0, c_sz = 0;
        if (gcl_cuda_rs_vram_cache_try_pop_pa((uint32_t)alloc_dev, (uint64_t)alloc_bytes, max_size, &c_bid, &c_va, &c_pa, &c_sz)) {
            bid = (uint64_t)c_bid;
            va = c_va;
            vram_pa = c_pa;
            buf_len = (size_t)c_sz;
            from_cache = 1;
        }
    }
    if (!from_cache) {
        if (alloc_dev_cs) EnterCriticalSection(&alloc_dc->dev_cs);
        uint64_t prefer_bar1 = gcl_cuda_rs_alloc_prefer_bar1(
            (uint64_t)alloc_bytes,
            g_ndevs,
            alloc_dc->peer_enabled_mask,
            alloc_dc->peer_prefer_bar1,
            alloc_dc->bar1_mapped_bytes,
            alloc_dc->vram_bytes);
        uint64_t alloc_flags = (prefer_bar1 ? 1ULL : 0ULL) | ((g_ndevs >= 2) ? 2ULL : 0ULL);
        int alloc_ok = (drv_req_full(h, GCL6_OP_ALLOC_VRAM, alloc_bytes, alloc_flags, NULL, 0, alloc_rep) == 0 && alloc_rep[2] != 0ULL);
        if (!alloc_ok) {
            size_t drained = gcl_vram_cache_drain_dev_locked(alloc_dev);
            if (drained > 0U) {
                memset(alloc_rep, 0, sizeof(alloc_rep));
                alloc_ok = (drv_req_full(h, GCL6_OP_ALLOC_VRAM, alloc_bytes, alloc_flags, NULL, 0, alloc_rep) == 0 && alloc_rep[2] != 0ULL);
            }
        }
        if (!alloc_ok) {
            if (alloc_dev_cs) LeaveCriticalSection(&alloc_dc->dev_cs);
            LeaveCriticalSection(&g_cs);
            NLOG("[nvcuda] cuMemAlloc(%zu) FAILED bid=%llu\n",
                 alloc_bytes, (unsigned long long)alloc_rep[2]);
            return CUDA_ERROR_OUT_OF_MEMORY;
        }
        bid = alloc_rep[2];
        alloc_dc->vram_alloc_bytes += alloc_bytes;
        if (alloc_dev_cs) LeaveCriticalSection(&alloc_dc->dev_cs);
        va = alloc_rep[3];
        vram_pa = alloc_rep[4];
        if (!va && drv_req(h, GCL6_OP_BUF_VA, bid, 0, NULL, 0, &va, NULL) != 0) {
            drv_req(h, GCL6_OP_FREE, bid, 0, NULL, 0, NULL, NULL);
            LeaveCriticalSection(&g_cs);
            return CUDA_ERROR_OUT_OF_MEMORY;
        }
    }
    for (int i = 0; i < GCL_MAX_BUFS; i++) {
        if (!g_bufs[i].used) {
            g_bufs[i] = (gcl_drv_buf){ (uint32_t)bid, va, buf_len, alloc_dev, 1, 0, 0, 0, 0, 0, vram_pa, NULL, 0ULL };
            gcl_buf_note_slot(i);
            *dptr = va;
            LeaveCriticalSection(&g_cs);
            gcl_peer_import_new_buf(alloc_dev, i, va, vram_pa, buf_len);
            if (gcl_zero_small_alloc_on() &&
                !(alloc_dc->hw_pending && alloc_dc->nb_graph_tag != 0U && alloc_dc->pending_tag == alloc_dc->nb_graph_tag)) {
                if (alloc_bytes <= 4096U) {
                    static __declspec(align(16)) const uint8_t z4k[4096] = { 0 };
                    if (alloc_dev_cs) EnterCriticalSection(&alloc_dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
                    if (!(alloc_dc->hw_pending && alloc_dc->nb_graph_tag != 0U && alloc_dc->pending_tag == alloc_dc->nb_graph_tag)) {
                        if (alloc_dc->nbatch) (void)flush_dev_batch(alloc_dev);
                        if (alloc_dc->d2d_q_cnt) (void)flush_dev_d2d_q(alloc_dev);
                        if (alloc_dc->w32_cnt) (void)flush_dev_w32_why(alloc_dev, 3);
                        GCL6_VRAM_XFER zxf = { GCL6_MAGIC, (uint32_t)bid, GCL6_XFER_STAGE_H2D, 0ULL, alloc_bytes, (uint64_t)(uintptr_t)z4k, 0ULL };
                        DWORD zret = 0;
                        if (gcl_ioctl(h, IOCTL_GCL6_VRAM_XFER, &zxf, sizeof(zxf), &zxf, sizeof(zxf), &zret, NULL)) {
                            alloc_dc->hw_pending = 0;
                            alloc_dc->pending_tag = 0;
                            alloc_dc->gr_multi_stream = 0;
                            alloc_dc->gr_all_nonblocking = 1;
                            alloc_dc->last_gr_stream = 0ULL;
                        }
                        alloc_dc->um_dirty = 1;
                    }
                    if (alloc_dev_cs) LeaveCriticalSection(&alloc_dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                } else {
                    if (gcl_memset_gr_async(va, 0U, alloc_bytes, NULL) == CUDA_SUCCESS) {
                        if (alloc_dev_cs) EnterCriticalSection(&alloc_dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
                        if (alloc_dc->nbatch) (void)flush_dev_batch(alloc_dev);
                        if (alloc_dc->hw_pending) {
                            g_sync_why = "alloc_zero";
                            (void)sync_dev_hw(alloc_dev);
                        }
                        if (alloc_dev_cs) LeaveCriticalSection(&alloc_dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                    }
                }
            }
            NLOG("[nvcuda] cuMemAlloc(%zu) -> 0x%llx%s\n", bytesize, (unsigned long long)va, from_cache ? " (vram_cache)" : "");
            if (bytesize >= 1048576) MLOG("[ms] alloc %zu MiB -> 0x%llx\n", bytesize >> 20, (unsigned long long)va);
            return CUDA_SUCCESS;
        }
    }
    LeaveCriticalSection(&g_cs);
    if (!(from_cache && gcl_cuda_rs_vram_cache_try_push_pa((uint32_t)alloc_dev, (uint32_t)bid, va, vram_pa, (uint64_t)buf_len))) {
        if (alloc_dev_cs) EnterCriticalSection(&alloc_dc->dev_cs);
        drv_req(h, GCL6_OP_FREE, bid, 0, NULL, 0, NULL, NULL);
        alloc_dc->um_dirty = 1;
        if (alloc_dev_cs) LeaveCriticalSection(&alloc_dc->dev_cs);
    }
    return CUDA_ERROR_OUT_OF_MEMORY;
}
static void gcl_pool_account_free(void *pool, uint64_t bytes);
DLLEXPORT CUresult cuMemFree_v2(CUdeviceptr dptr) {
    if (!dptr) return CUDA_SUCCESS;
    EnterCriticalSection(&g_cs);
    uint64_t off = 0;
    gcl_drv_buf *b = find_buf_cur_first(dptr, &off);
    if (b && off == 0 && !b->is_vmm) {
        int b_dev = b->dev;
        uint32_t b_id = b->id;
        void *b_pool = b->pool;
        size_t b_len = b->len;
        uint64_t b_va = b->va;
        uint64_t b_vram_pa = b->vram_pa;
        uint64_t b_peer_mask = b->peer_mapped_mask;
        int b_is_ipc = b->is_ipc;
        int b_is_managed = b->is_managed;
        gcl_drv_dev *free_dc = &g_devs[b_dev];
        int free_dev_cs = free_dc->dev_cs_init;
        if (g_last_buf == b) g_last_buf = NULL;
        b->pool = NULL;
        b->peer_mapped_mask = 0ULL;
        b->used = 0;
        LeaveCriticalSection(&g_cs);
        if (b_peer_mask) {
            for (int d = 0; d < g_ndevs && d < 64; d++) {
                if (b_peer_mask & (1ULL << d)) {
                    gcl_peer_unmap_one(d, b_va, b_len, 0);
                    InterlockedDecrement(&free_dc->peer_imported_count);
                }
            }
        }
        if (free_dev_cs) EnterCriticalSection(&free_dc->dev_cs);
        if (free_dc->nbatch) flush_dev_batch(b_dev);
        if (free_dc->hw_pending) sync_dev_hw(b_dev);
        int cached = 0;
        if (!(gcl_env_flags() & GCL_ENV_NO_VRAM_CACHE) &&
            !b_is_ipc && !b_is_managed && !b_peer_mask &&
            b_len > 0 && b_len <= (size_t)GCL_VRAM_CACHE_MAX_ENTRY_BYTES &&
            b_id != 0U && b_va != 0ULL) {
            cached = (int)gcl_cuda_rs_vram_cache_try_push_pa((uint32_t)b_dev, b_id, b_va, b_vram_pa, (uint64_t)b_len);
        }
        if (!cached) {
            drv_req(free_dc->h, GCL6_OP_FREE, b_id, 0, NULL, 0, NULL, NULL);
            free_dc->um_dirty = 1;
        }
        if (free_dev_cs) LeaveCriticalSection(&free_dc->dev_cs);
        if (b_pool) {
            gcl_pool_account_free(b_pool, (uint64_t)b_len);
        }
        return CUDA_SUCCESS;
    }
    LeaveCriticalSection(&g_cs);
    return CUDA_SUCCESS;
}
static volatile LONG64 g_gp_h2d_uva = 0;
static volatile LONG64 g_gp_h2d_mdl = 0;
static volatile LONG64 g_gp_h2d_batch = 0;
static volatile LONG64 g_gp_h2d_ms = 0;
static volatile LONG64 g_gp_d2h_cnt = 0;
static uint64_t find_uva_va(const void *p, size_t len, int dev);
static void *find_uva_host_ptr(CUdeviceptr gpu_va);
static uint64_t find_uva_any(const void *p, size_t len, int dev, void **out_host);
static uint64_t g_watch_va = 0ULL;
static int g_watch_init = 0;
static inline void watch_va_init(void) {
    if (!g_watch_init) {
        const char *e = getenv("GCL6_WATCH_VA");
        if (e && e[0]) g_watch_va = _strtoui64(e, NULL, 16);
        g_watch_init = 1;
    }
}
static inline void watch_va_xfer(const char *op, uint64_t dst, const void *src, size_t n) {
    watch_va_init();
    if (!g_watch_va || !n) return;
    if (dst <= g_watch_va && dst + n > g_watch_va) {
        uint32_t v[4] = {0};
        if (src) {
            size_t roff = (size_t)(g_watch_va - dst);
            size_t cp = (n - roff < 16) ? (n - roff) : 16;
            memcpy(v, (const uint8_t *)src + roff, cp);
        }
        fprintf(stderr, "[WVA %s] dst=%llx n=%zu d=%08x %08x %08x %08x\n",
                op, (unsigned long long)dst, n, v[0], v[1], v[2], v[3]);
        fflush(stderr);
    }
}
#define GCL_H2D_RING_BANK (16U << 20)
#define GCL_H2D_ZERO_BYTES 65536U
#define GCL_H2D_RING_TOTAL (2U * GCL_H2D_RING_BANK + GCL_H2D_ZERO_BYTES)
#define GCL_D2H_STG_BYTES (8U << 20)
static int gcl_graph_prof_on(void) {
    static int cached = -1;
    if (cached < 0) cached = getenv("GCL6_GRAPH_PROF") ? 1 : 0;
    return cached;
}
static size_t gcl_h2d_unpin_cap(void) {
    static size_t cached = (size_t)-1;
    if (cached == (size_t)-1) {
        const char *ev = getenv("GCL6_H2D_UNPIN_CAP_MB");
        long long mb = (ev && ev[0]) ? _atoi64(ev) : 256LL;
        if (mb < 0) mb = 0;
        cached = (size_t)mb << 20;
    }
    return cached;
}
static size_t gcl_d2h_unpin_cap(void) {
    static size_t cached = (size_t)-1;
    if (cached == (size_t)-1) {
        const char *ev = getenv("GCL6_D2H_UNPIN_CAP_MB");
        long long mb = (ev && ev[0]) ? _atoi64(ev) : 0LL;
        if (mb < 0) mb = 0;
        cached = (size_t)mb << 20;
    }
    return cached;
}
static uint64_t gcl_h2d_ring_snapshot_bank(int dev, const void *src, size_t n, uint32_t *out_bank);
static uint64_t gcl_h2d_ring_snapshot(int dev, const void *src, size_t n);
static void gcl_h2d_ring_ensure(int dev);
static void gcl_d2h_stg_ensure(int dev);
static CUresult cuMemcpyHtoD_v2_impl(CUdeviceptr dstDevice, const void *srcHost, size_t ByteCount);
DLLEXPORT CUresult cuMemcpyHtoD_v2(CUdeviceptr dstDevice, const void *srcHost, size_t ByteCount) {
    if (!qpc_prof_on()) return cuMemcpyHtoD_v2_impl(dstDevice, srcHost, ByteCount);
    LONG64 t0 = qp_now();
    CUresult r = cuMemcpyHtoD_v2_impl(dstDevice, srcHost, ByteCount);
    InterlockedIncrement64(&g_qp_h2d_cnt);
    InterlockedAdd64(&g_qp_h2d_bytes, (LONG64)ByteCount);
    InterlockedAdd64(&g_qp_h2d_ticks, qp_now() - t0);
    return r;
}
static CUresult gcl_wait_host_source_all(const void *ptr, size_t n);
static CUresult cuMemcpyHtoD_v2_impl(CUdeviceptr dstDevice, const void *srcHost, size_t ByteCount) {
    watch_va_xfer("H2D", (uint64_t)dstDevice, srcHost, ByteCount);
    if (!ByteCount) return CUDA_SUCCESS;
    uint64_t off = 0;
    gcl_drv_buf *b = find_buf_cur_first(dstDevice, &off);
    if (!b) return CUDA_ERROR_INVALID_VALUE;
    void *real_src = (void *)srcHost;
    uint64_t uva_in = find_uva_any(srcHost, ByteCount, b->dev, &real_src);
    if (real_src != srcHost) srcHost = real_src;
    if (g_ndevs > 0) {
        CUresult wait_rc = gcl_wait_host_source_all(srcHost, ByteCount);
        if (wait_rc != CUDA_SUCCESS) return wait_rc;
    }
    ensure_um_doorbell(b->dev);
    {
        gcl_drv_dev *dc0 = &g_devs[b->dev];
        gcl_rs_h2d_plan_in hin0 = {
            (uint64_t)dstDevice, off, b->len, (uint64_t)(uintptr_t)srcHost, (uint64_t)ByteCount,
            uva_in, (uint64_t)gcl_h2d_unpin_cap(),
            (g_in_w32_fb ? GCL_RS_H2D_FLG_IN_W32_FB : 0U) |
            (dc0->um_ready ? GCL_RS_H2D_FLG_UM_READY : 0U) |
            (dc0->um.push_va != 0ULL ? GCL_RS_H2D_FLG_PUSH_VA : 0U) |
            (gcl_w32_on() ? GCL_RS_H2D_FLG_W32_ON : 0U),
            0U, (uint32_t)GCL_H2D_RING_BANK, 0U
        };
        gcl_rs_h2d_plan_out hout0 = {0};
        gcl_cuda_rs_xfer_plan_h2d(&hin0, &hout0);
        if (hout0.route == GCL_RS_H2D_ROUTE_W32) {
            gcl_drv_dev *dc = dc0;
            int use_dev_cs = dc->dev_cs_init;
            if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
            if (dc->d2d_q_cnt) { CUresult r = flush_dev_d2d_q(b->dev); if (r != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return r; } }
            if (dc->nbatch) { CUresult r = flush_dev_batch(b->dev); if (r != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return r; } }
            uint32_t nw32 = (uint32_t)(ByteCount / 4);
            if (dc->w32_cnt + nw32 > 128U) { CUresult r = flush_dev_w32_why(b->dev, 2); if (r != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return r; } }
            for (uint32_t k = 0; k < nw32; k++) {
                uint32_t v = 0;
                memcpy(&v, (const uint8_t *)srcHost + k * 4U, 4);
                dc->w32_va[dc->w32_cnt] = (uint64_t)dstDevice + k * 4ULL;
                dc->w32_val[dc->w32_cnt] = v;
                dc->w32_cnt++;
            }
            if (qpc_prof_on()) InterlockedIncrement64(&g_qp_h2d_p_w32);
            gcl_prof_inc(GCL_PROF_H2D_UM_COPIES);
            CUresult wr = (dc->w32_cnt >= 128U) ? flush_dev_w32_why(b->dev, 2) : CUDA_SUCCESS;
            if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
            return wr;
        }
    }
    if (g_devs[b->dev].nbatch) flush_dev_batch(b->dev);
    if (g_devs[b->dev].d2d_q_cnt) flush_dev_d2d_q(b->dev);
    if (g_devs[b->dev].w32_cnt) flush_dev_w32_why(b->dev, 3);
    g_devs[b->dev].um_dirty = 1;
    gcl_rs_h2d_plan_out hout = {0};
    {
        gcl_drv_dev *dc = &g_devs[b->dev];
        int ce2_um_live = (dc->um_ready && ((((volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100))[19] & 1U) != 0U));
        int ce2_kmd_live = (!dc->um_ready && dc->is_wddm && dc->ce2_ready);
        int ce2_live = (ce2_um_live || ce2_kmd_live);
        gcl_rs_h2d_plan_in hin = {
            (uint64_t)dstDevice, off, b->len, (uint64_t)(uintptr_t)srcHost, (uint64_t)ByteCount,
            uva_in, (uint64_t)gcl_h2d_unpin_cap(),
            GCL_RS_H2D_FLG_IN_W32_FB |
            (ce2_live ? GCL_RS_H2D_FLG_CE2_LIVE : 0U) |
            (dc->hw_pending ? GCL_RS_H2D_FLG_HW_PENDING : 0U) |
            (dc->gr_all_nonblocking ? GCL_RS_H2D_FLG_GR_ALL_NB : 0U) |
            (dc->sticky_err ? GCL_RS_H2D_FLG_STICKY_ERR : 0U),
            dc->nb_graph_tag, (uint32_t)GCL_H2D_RING_BANK, 0U
        };
        gcl_cuda_rs_xfer_plan_h2d(&hin, &hout);
        if (hout.rmw_flags & GCL_RS_H2D_RMW_NEED_RING) gcl_h2d_ring_ensure(b->dev);
        if (hout.route == GCL_RS_H2D_ROUTE_CE2_NB || hout.route == GCL_RS_H2D_ROUTE_UVA ||
            hout.route == GCL_RS_H2D_ROUTE_RING_PP || hout.route == GCL_RS_H2D_ROUTE_RING_SINGLE) {
        uint64_t uva = hout.use_uva ? uva_in : 0ULL;
        int use_dev_cs = dc->dev_cs_init;
        if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
        {
            CUresult prior = CUDA_SUCCESS;
            if (dc->d2d_q_cnt) prior = flush_dev_d2d_q(b->dev);
            if (prior == CUDA_SUCCESS && dc->w32_cnt) prior = flush_dev_w32_why(b->dev, 3);
            if (prior == CUDA_SUCCESS && dc->nbatch) prior = flush_dev_batch(b->dev);
            if (prior != CUDA_SUCCESS) {
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                return prior;
            }
        }
        if (ce2_um_live && hout.route == GCL_RS_H2D_ROUTE_CE2_NB && dc->hw_pending && dc->gr_all_nonblocking && dc->nb_graph_tag != 0U) {
            uint64_t src_va = uva;
            uint32_t used_bank = 0xFFFFFFFFU;
            if (!src_va) {
                src_va = gcl_h2d_ring_snapshot_bank(b->dev, srcHost, ByteCount, &used_bank);
            }
            if (src_va) {
                GCL6_VRAM_XFER xf = { GCL6_MAGIC, b->id, 7U, off, ByteCount, src_va, 0 };
                DWORD ret = 0;
                if (gcl_ioctl(dc->h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL) && xf.rep == ByteCount) {
                    uint32_t ce_tag = (uint32_t)xf.offset;
                    if (used_bank < 2U) dc->h2d_ring_ce2_tag[used_bank] = ce_tag;
                    CUresult wr = gcl_wait_ce2_tag(dc, ce_tag);
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                    if (wr == CUDA_SUCCESS) {
                        if (wf_on()) {
                            void *fp = g_wf_flag ? find_uva_host_ptr((CUdeviceptr)g_wf_flag) : NULL;
                            fprintf(stderr, "[WF-H2D-CE2] dst=0x%llx len=%zu tag=%u wf=%llx/%u cur=%u\n",
                                    (unsigned long long)dstDevice, ByteCount, ce_tag,
                                    (unsigned long long)g_wf_flag, g_wf_want, fp ? *(volatile uint32_t *)fp : 0xDEADU);
                        }
                        InterlockedIncrement64(&g_gp_h2d_uva);
                        gcl_prof_inc(GCL_PROF_H2D_KMD_COPIES);
                        if (qpc_prof_on()) InterlockedIncrement64(uva ? &g_qp_h2d_p_ce2uva : &g_qp_h2d_p_ce2ring);
                        return CUDA_SUCCESS;
                    }
                    fprintf(stderr, "[nvcuda] H2D CE2-NB wait fail va=0x%llx len=%zu tag=%u\n",
                            (unsigned long long)dstDevice, ByteCount, ce_tag);
                    fflush(stderr);
                    return wr;
                }
            }
        }
        if (uva) {
            ULONGLONG tu0 = GetTickCount64();
            GCL6_VRAM_XFER xf = { GCL6_MAGIC, b->id, 6U, off, ByteCount, uva, 0 };
            DWORD ret = 0;
            if (gcl_ioctl(dc->h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL) &&
                xf.rep == ByteCount) {
                InterlockedIncrement64(&g_gp_h2d_uva);
                gcl_prof_inc(GCL_PROF_H2D_KMD_COPIES);
                if (qpc_prof_on()) InterlockedIncrement64(ce2_live ? &g_qp_h2d_p_ce2uva : &g_qp_h2d_p_stage);
                InterlockedAdd64(&g_gp_h2d_ms, (LONG64)(GetTickCount64() - tu0));
                dc->hw_pending = 0;
                dc->pending_tag = 0;
                dc->gr_multi_stream = 0;
                dc->gr_all_nonblocking = 1;
                dc->last_gr_stream = 0ULL;
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                return CUDA_SUCCESS;
            }
        }
        if (!uva && !dc->sticky_err && dc->h2d_ring_host && dc->h2d_ring_va &&
            (hout.route == GCL_RS_H2D_ROUTE_RING_PP || hout.route == GCL_RS_H2D_ROUTE_RING_SINGLE || hout.route == GCL_RS_H2D_ROUTE_CE2_NB)) {
            int use_pp = (hout.route == GCL_RS_H2D_ROUTE_RING_PP && ce2_um_live);
            int max_bk = use_pp ? 2 : 1;
            for (int bk = 0; bk < max_bk; bk++) {
                if (dc->h2d_ring_ce2_tag[bk] != 0U && dc->um_ready) {
                    if (gcl_wait_ce2_tag(dc, dc->h2d_ring_ce2_tag[bk]) == CUDA_SUCCESS)
                        dc->h2d_ring_ce2_tag[bk] = 0U;
                }
            }
            int any_gr = 0;
            for (int bk = 0; bk < max_bk; bk++) {
                if (dc->h2d_ring_gr_tag[bk] != 0U) {
                    int gr_done = 0;
                    if (dc->um_ready && dc->um.sem_va) {
                        volatile uint32_t *sem = (volatile uint32_t *)(uintptr_t)dc->um.sem_va;
                        if ((int32_t)(*sem - dc->h2d_ring_gr_tag[bk]) >= 0) gr_done = 1;
                    }
                    if (!gr_done) any_gr = 1;
                    else dc->h2d_ring_gr_tag[bk] = 0U;
                }
            }
            if ((any_gr || dc->hw_pending) && dc->hw_pending) {
                g_sync_why = use_pp ? "h2d_sync_pp" : "h2d_sync_bank0";
                sync_dev_hw(b->dev);
                if (!dc->hw_pending) {
                    for (int bk = 0; bk < max_bk; bk++) dc->h2d_ring_gr_tag[bk] = 0U;
                }
            }
            int banks_idle = (!dc->sticky_err && !dc->hw_pending);
            for (int bk = 0; bk < max_bk && banks_idle; bk++) {
                if (dc->h2d_ring_ce2_tag[bk] != 0U || dc->h2d_ring_gr_tag[bk] != 0U) banks_idle = 0;
            }
            if (banks_idle) {
                ULONGLONG tu0 = GetTickCount64();
                size_t done = 0;
                int ok_all = 1;
                if (use_pp) {
                    uint32_t bank = 0U;
                    uint32_t inflight_tag[2] = { 0U, 0U };
                    while (done < ByteCount) {
                        size_t ch = ByteCount - done;
                        if (ch > GCL_H2D_RING_BANK) ch = GCL_H2D_RING_BANK;
                        if (inflight_tag[bank] != 0U) {
                            if (gcl_wait_ce2_tag(dc, inflight_tag[bank]) != CUDA_SUCCESS) {
                                ok_all = 0;
                                break;
                            }
                            inflight_tag[bank] = 0U;
                        }
                        uint8_t *dst_p = dc->h2d_ring_host + (size_t)bank * GCL_H2D_RING_BANK;
                        uint64_t src_v = dc->h2d_ring_va + (uint64_t)bank * GCL_H2D_RING_BANK;
                        memcpy(dst_p, (const uint8_t *)srcHost + done, ch);
                        _mm_sfence();
                        GCL6_VRAM_XFER xf = { GCL6_MAGIC, b->id, 7U, off + done, ch, src_v, 0 };
                        DWORD ret = 0;
                        if (!gcl_ioctl(dc->h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL) ||
                            xf.rep != ch) {
                            ok_all = 0;
                            break;
                        }
                        inflight_tag[bank] = (uint32_t)xf.offset;
                        done += ch;
                        bank ^= 1U;
                    }
                    for (int bk = 0; bk < 2; bk++) {
                        if (inflight_tag[bk] != 0U) {
                            if (gcl_wait_ce2_tag(dc, inflight_tag[bk]) != CUDA_SUCCESS) ok_all = 0;
                            inflight_tag[bk] = 0U;
                        }
                    }
                } else {
                    while (done < ByteCount) {
                        size_t ch = ByteCount - done;
                        if (ch > GCL_H2D_RING_BANK) ch = GCL_H2D_RING_BANK;
                        memcpy(dc->h2d_ring_host, (const uint8_t *)srcHost + done, ch);
                        _mm_sfence();
                        GCL6_VRAM_XFER xf = { GCL6_MAGIC, b->id, 6U, off + done, ch, dc->h2d_ring_va, 0 };
                        DWORD ret = 0;
                        if (!gcl_ioctl(dc->h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL) ||
                            xf.rep != ch) {
                            ok_all = 0;
                            break;
                        }
                        done += ch;
                    }
                }
                if (done > 0) {
                    dc->hw_pending = 0;
                    dc->pending_tag = 0;
                    dc->gr_multi_stream = 0;
                    dc->gr_all_nonblocking = 1;
                    dc->last_gr_stream = 0ULL;
                    if (use_pp) { dc->h2d_ring_bank = 0U; dc->h2d_ring_off = 0U; }
                    else if (dc->h2d_ring_bank == 0U) dc->h2d_ring_off = 0U;
                }
                if (ok_all) {
                    InterlockedIncrement64(&g_gp_h2d_uva);
                    gcl_prof_inc(GCL_PROF_H2D_KMD_COPIES);
                    if (qpc_prof_on()) InterlockedIncrement64(ce2_live ? &g_qp_h2d_p_ce2ring : &g_qp_h2d_p_stage);
                    InterlockedAdd64(&g_gp_h2d_ms, (LONG64)(GetTickCount64() - tu0));
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                    return CUDA_SUCCESS;
                }
            }
        }
            if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        }
    }
    __declspec(align(16)) uint8_t pad4k[4096];
    const void *src = srcHost;
    size_t send = ByteCount;
    size_t tail_rem = 0;
    uint64_t xoff = off;
    void *aligned_tmp = NULL;
    if (hout.rmw_flags & GCL_RS_H2D_RMW_STACK_PAD) {
        uint8_t *dstp = pad4k;
        uint64_t aoff = hout.xoff;
        size_t padded = (size_t)hout.send_len;
        size_t lead = (size_t)hout.lead;
        xoff = aoff;
        if (hout.rmw_flags & GCL_RS_H2D_RMW_HEAD) {
            GCL6_VRAM_XFER xrd = { GCL6_MAGIC, b->id, GCL6_XFER_STAGE_D2H, aoff, 16, (uint64_t)(uintptr_t)dstp, 0 };
            DWORD rr = 0;
            gcl_ioctl(g_devs[b->dev].h, IOCTL_GCL6_VRAM_XFER, &xrd, sizeof(xrd), &xrd, sizeof(xrd), &rr, NULL);
        }
        if (hout.rmw_flags & GCL_RS_H2D_RMW_TAIL) {
            size_t tail_off = aoff + (padded - 16);
            GCL6_VRAM_XFER xrd = { GCL6_MAGIC, b->id, GCL6_XFER_STAGE_D2H, tail_off, 16, (uint64_t)(uintptr_t)(dstp + (padded - 16)), 0 };
            DWORD rr = 0;
            gcl_ioctl(g_devs[b->dev].h, IOCTL_GCL6_VRAM_XFER, &xrd, sizeof(xrd), &xrd, sizeof(xrd), &rr, NULL);
        }
        memcpy(dstp + lead, srcHost, ByteCount);
        src = dstp;
        send = padded;
    } else if (hout.rmw_flags & GCL_RS_H2D_RMW_HEAP_PAD) {
        uint64_t aoff = hout.xoff;
        size_t padded = (size_t)hout.send_len;
        size_t lead = (size_t)hout.lead;
        aligned_tmp = _aligned_malloc(padded, 4096);
        if (aligned_tmp) {
            if (hout.rmw_flags & GCL_RS_H2D_RMW_HEAD) {
                __declspec(align(16)) uint8_t head16[16];
                memset(head16, 0, sizeof(head16));
                GCL6_VRAM_XFER xrd = { GCL6_MAGIC, b->id, GCL6_XFER_STAGE_D2H, aoff, 16, (uint64_t)(uintptr_t)head16, 0 };
                DWORD rr = 0;
                gcl_ioctl(g_devs[b->dev].h, IOCTL_GCL6_VRAM_XFER, &xrd, sizeof(xrd), &xrd, sizeof(xrd), &rr, NULL);
                memcpy(aligned_tmp, head16, 16);
            }
            if (hout.rmw_flags & GCL_RS_H2D_RMW_TAIL) {
                size_t tail_off = aoff + (padded - 16);
                __declspec(align(16)) uint8_t tail16[16];
                memset(tail16, 0, sizeof(tail16));
                GCL6_VRAM_XFER xrd = { GCL6_MAGIC, b->id, GCL6_XFER_STAGE_D2H, tail_off, 16, (uint64_t)(uintptr_t)tail16, 0 };
                DWORD rr = 0;
                gcl_ioctl(g_devs[b->dev].h, IOCTL_GCL6_VRAM_XFER, &xrd, sizeof(xrd), &xrd, sizeof(xrd), &rr, NULL);
                memcpy((uint8_t *)aligned_tmp + (padded - 16), tail16, 16);
            }
            memcpy((uint8_t *)aligned_tmp + lead, srcHost, hout.tail_rem ? padded : ByteCount);
            xoff = aoff;
            src = aligned_tmp;
            send = padded;
            tail_rem = (size_t)hout.tail_rem;
        }
    }
    if (getenv("GCL6_H2D_PROF")) {
        static volatile LONG g_hsp_cnt = 0;
        LONG c = InterlockedIncrement(&g_hsp_cnt);
        if (c <= 16 || (c % 2000) == 0) {
            fprintf(stderr, "[h2dprof] sync#%ld n=%zu d=0x%llx s=%p align=%u\n",
                    c, ByteCount, (unsigned long long)dstDevice, srcHost, (unsigned)(((uint64_t)off | (uintptr_t)srcHost | ByteCount) & 15));
            fflush(stderr);
        }
    }
    if (ByteCount >= 1048576) MLOG("[ms] H2D %zu MiB -> 0x%llx+0x%llx (align=%u)\n", ByteCount >> 20, (unsigned long long)dstDevice, (unsigned long long)off, (unsigned)((uintptr_t)src & 15));
    else { static uint32_t g_sh2d = 0; if ((++g_sh2d % 50) == 1) MLOG("[ms] H2D_small#%u len=%zu -> 0x%llx+0x%llx\n", g_sh2d, ByteCount, (unsigned long long)dstDevice, (unsigned long long)off); }
    GCL6_VRAM_XFER xf = { GCL6_MAGIC, b->id, GCL6_XFER_STAGE_H2D, xoff, send, (uint64_t)(uintptr_t)src, 0 };
    DWORD ret = 0;
    ULONGLONG t_h2d0 = GetTickCount64();
    int h2d_dev_cs = g_devs[b->dev].dev_cs_init;
    if (h2d_dev_cs) EnterCriticalSection(&g_devs[b->dev].dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
    {
        gcl_drv_dev *hdc = &g_devs[b->dev];
        CUresult prior = CUDA_SUCCESS;
        if (hdc->d2d_q_cnt) prior = flush_dev_d2d_q(b->dev);
        if (prior == CUDA_SUCCESS && hdc->w32_cnt) prior = flush_dev_w32_why(b->dev, 3);
        if (prior == CUDA_SUCCESS && hdc->nbatch) prior = flush_dev_batch(b->dev);
        if (prior != CUDA_SUCCESS) {
            if (h2d_dev_cs) LeaveCriticalSection(&g_devs[b->dev].dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
            if (aligned_tmp) _aligned_free(aligned_tmp);
            return prior;
        }
    }
    BOOL ok = gcl_ioctl(g_devs[b->dev].h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL);
    if (h2d_dev_cs) LeaveCriticalSection(&g_devs[b->dev].dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
    InterlockedIncrement64(&g_gp_h2d_mdl);
    if (ok) gcl_prof_inc(GCL_PROF_H2D_KMD_COPIES);
    if (qpc_prof_on()) InterlockedIncrement64(&g_qp_h2d_p_mdl);
    InterlockedAdd64(&g_gp_h2d_ms, (LONG64)(GetTickCount64() - t_h2d0));
    if (gcl_graph_prof_on()) {
        ULONGLONG dt = GetTickCount64() - t_h2d0;
        if (dt >= 50ULL) {
            fprintf(stderr, "[gprof] H2D va=0x%llx len=%zu ok=%d dt=%llums\n",
                    (unsigned long long)dstDevice, send, (int)ok, (unsigned long long)dt);
            fflush(stderr);
        }
    }
    if (aligned_tmp) _aligned_free(aligned_tmp);
    if (!ok || xf.rep != send) {
        uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_HW_STATUS, 0, 0, 0, 0, 0, 0 }, rep[8] = { 0 };
        GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
        DWORD r2 = 0;
        gcl_ioctl(g_devs[b->dev].h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &r2, NULL);
        fprintf(stderr, "[nvcuda] H2D FAIL va=0x%llx blen=%zu off=%llu len=%zu rep=%llu dt=%llu rc=%d exc=%08x st=%08x addr=%08x data=%08x\n",
                (unsigned long long)dstDevice, b->len, (unsigned long long)off, send, (unsigned long long)xf.rep,
                (unsigned long long)(GetTickCount64() - t_h2d0), (int32_t)(uint32_t)rep[3],
                (uint32_t)rep[6], (uint32_t)(rep[6] >> 32), (uint32_t)rep[7], (uint32_t)(rep[7] >> 32));
        fprintf(stderr, "[H2D-DIAG] pend=%d all_nb=%d last_st=%llx multi=%d um_r=%d ce2=%u uva=%llx\n",
                g_devs[b->dev].hw_pending, g_devs[b->dev].gr_all_nonblocking,
                (unsigned long long)g_devs[b->dev].last_gr_stream, g_devs[b->dev].gr_multi_stream,
                g_devs[b->dev].um_ready,
                g_devs[b->dev].um_ready ? ((volatile uint32_t *)(uintptr_t)(g_devs[b->dev].um.sem_va + 0x100))[19] : 0U,
                (unsigned long long)find_uva_va(srcHost, ByteCount, b->dev));
        fflush(stderr);
        return CUDA_ERROR_UNKNOWN;
    }
    if (tail_rem > 0) {
        __declspec(align(16)) uint8_t tail16[16];
        memset(tail16, 0, sizeof(tail16));
        memcpy(tail16, (const uint8_t *)srcHost + send, tail_rem);
        GCL6_VRAM_XFER xt = { GCL6_MAGIC, b->id, GCL6_XFER_STAGE_H2D, xoff + send, tail_rem, (uint64_t)(uintptr_t)tail16, 0 };
        DWORD tr = 0;
        if (h2d_dev_cs) EnterCriticalSection(&g_devs[b->dev].dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
        BOOL tok = gcl_ioctl(g_devs[b->dev].h, IOCTL_GCL6_VRAM_XFER, &xt, sizeof(xt), &xt, sizeof(xt), &tr, NULL);
        if (h2d_dev_cs) LeaveCriticalSection(&g_devs[b->dev].dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        if (!tok || xt.rep != tail_rem) {
            fprintf(stderr, "[nvcuda] H2D tail FAIL va=0x%llx off=%llu len=%zu rep=%llu\n",
                    (unsigned long long)dstDevice, (unsigned long long)(xoff + send), tail_rem, (unsigned long long)xt.rep);
            fflush(stderr);
            return CUDA_ERROR_UNKNOWN;
        }
    }
    if (ByteCount >= 1048576) MLOG("[ms] H2D done %zu MiB dt=%llu\n", ByteCount >> 20, (unsigned long long)(GetTickCount64() - t_h2d0));
    return CUDA_SUCCESS;
}
static CUresult gcl_queue_d2d_batch_st(int dev, uint64_t sVa, uint64_t dVa, size_t ByteCount, CUstream st);
static CUresult cuMemcpyDtoH_v2_impl(void *dstHost, CUdeviceptr srcDevice, size_t ByteCount);
DLLEXPORT CUresult cuMemcpyDtoH_v2(void *dstHost, CUdeviceptr srcDevice, size_t ByteCount) {
    if (!qpc_prof_on()) return cuMemcpyDtoH_v2_impl(dstHost, srcDevice, ByteCount);
    g_qp_sync_bkt = QP_SYNC_DTOH;
    LONG64 t0 = qp_now();
    CUresult r = cuMemcpyDtoH_v2_impl(dstHost, srcDevice, ByteCount);
    InterlockedIncrement64(&g_qp_d2h_cnt);
    InterlockedAdd64(&g_qp_d2h_bytes, (LONG64)ByteCount);
    InterlockedAdd64(&g_qp_d2h_ticks, qp_now() - t0);
    return r;
}
static CUresult cuMemcpyDtoH_v2_impl(void *dstHost, CUdeviceptr srcDevice, size_t ByteCount) {
    if (!ByteCount) return CUDA_SUCCESS;
    uint64_t off = 0;
    gcl_drv_buf *b = find_buf_cur_first(srcDevice, &off);
    if (!b) return CUDA_ERROR_INVALID_VALUE;
    void *in_dst = dstHost;
    void *real_dst = dstHost;
    uint64_t uva_in = find_uva_any(dstHost, ByteCount, b->dev, &real_dst);
    if (real_dst != dstHost) dstHost = real_dst;
    ensure_um_doorbell(b->dev);
    gcl_drv_dev *dc_d2h = &g_devs[b->dev];
    int ce2_live_d2h = (dc_d2h->um_ready && ((((volatile uint32_t *)(uintptr_t)(dc_d2h->um.sem_va + 0x100))[19] & 1U) != 0U)) ||
                       (!dc_d2h->um_ready && dc_d2h->is_wddm && dc_d2h->ce2_ready);
    uint32_t d2h_um_flags = 0U;
    if (!(gcl_env_flags() & GCL_ENV_NO_UM_GPFIFO) && dc_d2h->um_ready && dc_d2h->um.push_va != 0ULL &&
        gcl_cuda_rs_copy_sass_supported(dc_d2h->boot0)) {
        d2h_um_flags |= GCL_RS_D2H_FLG_UM_GR_COPY;
    }
    if ((b->va & 15ULL) == 0ULL) d2h_um_flags |= GCL_RS_D2H_FLG_BUF_VA_A16;
    if (((uint64_t)srcDevice & 15ULL) == 0ULL) d2h_um_flags |= GCL_RS_D2H_FLG_SRC_VA_A16;
    gcl_rs_d2h_plan_in din = {
        off, b->len, (uint64_t)(uintptr_t)dstHost, (uint64_t)ByteCount,
        uva_in, (uint64_t)gcl_d2h_unpin_cap(), ce2_live_d2h ? 1U : 0U, dc_d2h->sticky_err ? 1U : 0U,
        d2h_um_flags, 0U
    };
    gcl_rs_d2h_plan_out dout = {0};
    gcl_cuda_rs_xfer_plan_d2h(&din, &dout);
    if (dout.route == GCL_RS_D2H_ROUTE_UM_UVA) {
        int d2h_dev_cs = dc_d2h->dev_cs_init;
        if (d2h_dev_cs) EnterCriticalSection(&dc_d2h->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
        CUresult qr = gcl_queue_d2d_batch_st(b->dev, (uint64_t)srcDevice, uva_in, ByteCount, NULL);
        if (qr == CUDA_SUCCESS) qr = flush_dev_batch(b->dev);
        if (qr == CUDA_SUCCESS) {
            g_sync_why = "d2h_um_uva";
            qr = sync_dev_hw(b->dev);
        }
        if (qr == CUDA_SUCCESS) {
            MemoryBarrier();
            InterlockedIncrement64(&g_gp_d2h_cnt);
            gcl_prof_inc(GCL_PROF_D2H_UM_COPIES);
        }
        if (d2h_dev_cs) LeaveCriticalSection(&dc_d2h->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return qr;
    }
    if (dout.route == GCL_RS_D2H_ROUTE_UM_STG) {
        gcl_drv_dev *dc = dc_d2h;
        gcl_d2h_stg_ensure(b->dev);
        int d2h_dev_cs = dc->dev_cs_init;
        if (d2h_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
        {
            CUresult prior = CUDA_SUCCESS;
            if (dc->d2d_q_cnt) prior = flush_dev_d2d_q(b->dev);
            if (prior == CUDA_SUCCESS && dc->w32_cnt) prior = flush_dev_w32_why(b->dev, 4);
            if (prior == CUDA_SUCCESS && dc->nbatch) prior = flush_dev_batch(b->dev);
            if (prior != CUDA_SUCCESS) {
                if (d2h_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                return prior;
            }
        }
        if (dc->d2h_stg_host && dc->d2h_stg_va) {
            uint64_t aoff = off - (uint64_t)dout.lead;
            size_t padded = ByteCount + (size_t)dout.pad_delta;
            CUresult qr = gcl_queue_d2d_batch_st(b->dev, b->va + aoff, dc->d2h_stg_va, padded, NULL);
            if (qr == CUDA_SUCCESS) qr = flush_dev_batch(b->dev);
            if (qr == CUDA_SUCCESS) {
                g_sync_why = "d2h_um_stg";
                qr = sync_dev_hw(b->dev);
            }
            if (qr == CUDA_SUCCESS) {
                MemoryBarrier();
                memcpy(dstHost, dc->d2h_stg_host + dout.lead, ByteCount);
                InterlockedIncrement64(&g_gp_d2h_cnt);
                gcl_prof_inc(GCL_PROF_D2H_UM_COPIES);
            }
            if (d2h_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
            return qr;
        }
        if (d2h_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
    }
    if (g_devs[b->dev].nbatch) flush_dev_batch(b->dev);
    if (g_devs[b->dev].d2d_q_cnt) flush_dev_d2d_q(b->dev);
    if (g_devs[b->dev].w32_cnt) flush_dev_w32_why(b->dev, 4);
    if (dout.route == GCL_RS_D2H_ROUTE_UVA) {
        int d2h_dev_cs = dc_d2h->dev_cs_init;
        if (d2h_dev_cs) EnterCriticalSection(&dc_d2h->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
        {
            CUresult prior = CUDA_SUCCESS;
            if (dc_d2h->d2d_q_cnt) prior = flush_dev_d2d_q(b->dev);
            if (prior == CUDA_SUCCESS && dc_d2h->w32_cnt) prior = flush_dev_w32_why(b->dev, 4);
            if (prior == CUDA_SUCCESS && dc_d2h->nbatch) prior = flush_dev_batch(b->dev);
            if (prior != CUDA_SUCCESS) {
                if (d2h_dev_cs) LeaveCriticalSection(&dc_d2h->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                return prior;
            }
        }
        GCL6_VRAM_XFER xf = { GCL6_MAGIC, b->id, 5U, off, ByteCount, uva_in, 0 };
        DWORD ret = 0;
        BOOL ok_u = (gcl_ioctl(dc_d2h->h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL) && xf.rep == ByteCount);
        if (ok_u) {
            dc_d2h->hw_pending = 0;
            dc_d2h->pending_tag = 0;
        }
        if (d2h_dev_cs) LeaveCriticalSection(&dc_d2h->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        if (ok_u) {
            gcl_prof_inc(GCL_PROF_D2H_KMD_COPIES);
            return CUDA_SUCCESS;
        }
    }
    if (dout.route == GCL_RS_D2H_ROUTE_STG) {
        gcl_drv_dev *dc = dc_d2h;
        gcl_d2h_stg_ensure(b->dev);
        int d2h_dev_cs = dc->dev_cs_init;
        if (d2h_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
        {
            CUresult prior = CUDA_SUCCESS;
            if (dc->d2d_q_cnt) prior = flush_dev_d2d_q(b->dev);
            if (prior == CUDA_SUCCESS && dc->w32_cnt) prior = flush_dev_w32_why(b->dev, 4);
            if (prior == CUDA_SUCCESS && dc->nbatch) prior = flush_dev_batch(b->dev);
            if (prior != CUDA_SUCCESS) {
                if (d2h_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                return prior;
            }
        }
        if (dc->d2h_stg_host && dc->d2h_stg_va) {
            size_t done = 0;
            int ok_all = 1;
            while (done < ByteCount) {
                size_t ch = ByteCount - done;
                if (ch > GCL_D2H_STG_BYTES) ch = GCL_D2H_STG_BYTES;
                GCL6_VRAM_XFER xf = { GCL6_MAGIC, b->id, 5U, off + done, ch, dc->d2h_stg_va, 0 };
                DWORD ret = 0;
                if (!gcl_ioctl(dc->h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL) ||
                    xf.rep != ch) {
                    ok_all = 0;
                    break;
                }
                memcpy((uint8_t *)dstHost + done, dc->d2h_stg_host, ch);
                done += ch;
            }
            if (done > 0) {
                dc->hw_pending = 0;
                dc->pending_tag = 0;
            }
            if (d2h_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
            if (ok_all) {
                InterlockedIncrement64(&g_gp_d2h_cnt);
                gcl_prof_inc(GCL_PROF_D2H_KMD_COPIES);
                return CUDA_SUCCESS;
            }
        } else {
            if (d2h_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        }
    }
    __declspec(align(16)) uint8_t pad4k[4096];
    void *dst = dstHost;
    size_t send = ByteCount;
    size_t lead = (size_t)dout.lead;
    uint64_t xoff = off;
    void *aligned_tmp = NULL;
    if (dout.pad_mode == GCL_RS_D2H_PAD_STACK_4K) {
        xoff = off - lead;
        dst = pad4k;
        send = ByteCount + (size_t)dout.pad_delta;
    } else if (dout.pad_mode == GCL_RS_D2H_PAD_HEAP) {
        size_t padded = ByteCount + (size_t)dout.pad_delta;
        xoff = off - lead;
        aligned_tmp = _aligned_malloc(padded, 4096);
        if (aligned_tmp) { dst = aligned_tmp; send = padded; }
    }
    GCL6_VRAM_XFER xf = { GCL6_MAGIC, b->id, GCL6_XFER_STAGE_D2H, xoff, send, (uint64_t)(uintptr_t)dst, 0 };
    DWORD ret = 0;
    ULONGLONG dt0 = gcl_graph_prof_on() ? GetTickCount64() : 0;
    int d2h_dev_cs = g_devs[b->dev].dev_cs_init;
    if (d2h_dev_cs) EnterCriticalSection(&g_devs[b->dev].dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
    {
        gcl_drv_dev *ddc = &g_devs[b->dev];
        CUresult prior = CUDA_SUCCESS;
        if (ddc->d2d_q_cnt) prior = flush_dev_d2d_q(b->dev);
        if (prior == CUDA_SUCCESS && ddc->w32_cnt) prior = flush_dev_w32_why(b->dev, 4);
        if (prior == CUDA_SUCCESS && ddc->nbatch) prior = flush_dev_batch(b->dev);
        if (prior != CUDA_SUCCESS) {
            if (d2h_dev_cs) LeaveCriticalSection(&g_devs[b->dev].dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
            if (aligned_tmp) _aligned_free(aligned_tmp);
            return prior;
        }
    }
    BOOL ok = gcl_ioctl(g_devs[b->dev].h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL);
    if (ok) { g_devs[b->dev].hw_pending = 0; g_devs[b->dev].pending_tag = 0; }
    if (d2h_dev_cs) LeaveCriticalSection(&g_devs[b->dev].dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
    InterlockedIncrement64(&g_gp_d2h_cnt);
    if (ok) gcl_prof_inc(GCL_PROF_D2H_KMD_COPIES);
    if (dt0) {
        ULONGLONG dt = GetTickCount64() - dt0;
        if (dt >= 50ULL) {
            fprintf(stderr, "[gprof] D2H va=0x%llx len=%zu ok=%d dt=%llums\n",
                    (unsigned long long)srcDevice, send, (int)ok, (unsigned long long)dt);
            fflush(stderr);
        }
    }
    if (ok && (dst == pad4k || aligned_tmp)) memcpy(dstHost, (uint8_t *)dst + lead, ByteCount);
    if (aligned_tmp) _aligned_free(aligned_tmp);
    if (!ok) {
        fprintf(stderr, "[nvcuda] D2H FAIL dst=%p in_dst=%p in_uva=0x%llx va=0x%llx off=%llu len=%zu gle=%lu\n",
                dstHost, in_dst, (unsigned long long)uva_in, (unsigned long long)srcDevice, (unsigned long long)off, send, (unsigned long)GetLastError());
        fflush(stderr);
        return CUDA_ERROR_UNKNOWN;
    }
    return CUDA_SUCCESS;
}
/* ===== Persistent double-buffered overlapped P2P staging ===== */
#define GCL_P2P_CHUNK (8ULL << 20)
typedef struct {
    HANDLE hDst;
    int dstDev;
    uint32_t dstId;
    uint64_t dstOff, dstBase;
    uint8_t *buf;
    uint64_t dstUva;
    size_t len;
    int ok;
    volatile LONG stop;
} gcl_p2p_arg;
static uint8_t *g_p2p_stg[2] = { NULL, NULL };
static int g_p2p_pinned = 0;
#pragma comment(lib, "Synchronization.lib")
static HANDLE g_p2p_th = NULL;
/* One producer under the peer SRW lock and one consumer. The state
 * publishes the request and its result. -1/2 mark parked waiters.
 * Idle workers sleep, including after the last block of a transfer. */
static __declspec(align(64)) volatile LONG g_p2p_state;
static void gcl_p2p_signal(LONG next, LONG parked) {
    if (InterlockedExchange(&g_p2p_state, next) == parked)
        WakeByAddressSingle((void *)&g_p2p_state);
}
static gcl_p2p_arg g_p2p_arg;
static SRWLOCK gcl_peer_transfer = SRWLOCK_INIT;
DLLEXPORT CUresult cuMemHostRegister_v2(void *p, size_t bytesize, unsigned int flags);

static BOOL gcl_p2p_dev_ioctl(int dev, HANDLE h, GCL6_VRAM_XFER *xf) {
    DWORD r = 0;
    if (dev >= 0 && dev < g_ndevs && g_devs[dev].dev_cs_init) {
        EnterCriticalSection(&g_devs[dev].dev_cs);
        BOOL ok;
        if (gcl_wddm_is_synth_handle(h)) {
            ok = gcl_wddm_transport_ioctl(gcl_wddm_handle_to_adapter(h), IOCTL_GCL6_VRAM_XFER, xf, sizeof(*xf), xf, sizeof(*xf), &r);
        } else {
            ok = DeviceIoControl(h, IOCTL_GCL6_VRAM_XFER, xf, sizeof(*xf), xf, sizeof(*xf), &r, NULL);
        }
        LeaveCriticalSection(&g_devs[dev].dev_cs);
        return ok;
    }
    return gcl_ioctl(h, IOCTL_GCL6_VRAM_XFER, xf, sizeof(*xf), xf, sizeof(*xf), &r, NULL);
}

/* Choose the transfer for each leg of each chunk independently. XFER 5/6
 * can fall back to a vec4 kernel. Use byte-addressed CE for odd tails
 * and offsets, keeping the same pinned buffers throughout the pipeline. */
static int gcl_p2p_leg(int dev, HANDLE h, uint32_t id, uint64_t base, uint64_t off,
                       size_t len, uint64_t uva, uint8_t *buf, int write) {
    uint32_t op = gcl_cuda_rs_xfer_plan_peer_leg(
        uva != 0ULL ? 1 : 0, off, (uint64_t)len, write ? 1 : 0,
        g_devs[dev].peer_enabled_mask != 0ULL ? 1 : 0,
        g_devs[dev].um_ready ? 1 : 0);
    if (op == 9U) {
        struct { uint64_t src, dst; uint32_t len, pad; } item = {
            write ? uva : base + off, write ? base + off : uva, (uint32_t)len, 0
        };
        GCL6_VRAM_XFER x = {GCL6_MAGIC, id, 9U, 0, 1, (uint64_t)(uintptr_t)&item, 0};
        return gcl_p2p_dev_ioctl(dev, h, &x) && x.rep == 1;
    }
    if (op == 7U) {
        GCL6_VRAM_XFER x = {GCL6_MAGIC, id, 7U, off, len, uva, 0};
        if (!gcl_p2p_dev_ioctl(dev, h, &x) || x.rep != len) return 0;
        uint32_t ce_tag = (uint32_t)x.offset;
        if (ce_tag) {
            for (unsigned sp = 0; sp < 4000000U; sp++) {
                if ((int32_t)(((volatile uint32_t *)(uintptr_t)g_devs[dev].um.sem_va)[0x380 / 4] - ce_tag) >= 0) break;
                if (sp < 256U) YieldProcessor();
                else Sleep(0);
            }
        }
        return 1;
    }
    GCL6_VRAM_XFER x = {GCL6_MAGIC, id, op, off, len, uva ? uva : (uint64_t)(uintptr_t)buf, 0};
    return gcl_p2p_dev_ioctl(dev, h, &x) && x.rep == len;
}

static DWORD WINAPI gcl_p2p_worker(LPVOID p) {
    gcl_p2p_arg *a = (gcl_p2p_arg *)p;
    for (;;) {
        for (unsigned spin=0; spin<2048 && g_p2p_state==0; ++spin) YieldProcessor();
        for (;;) {
            LONG prior = InterlockedCompareExchange(&g_p2p_state, -1, 0);
            if (prior > 0) break;
            LONG waiting = -1;
            if (!WaitOnAddress(&g_p2p_state, &waiting, sizeof(waiting), INFINITE)) Sleep(1);
        }
        if (a->stop) break;
        a->ok = gcl_p2p_leg(a->dstDev, a->hDst, a->dstId, a->dstBase, a->dstOff,
                            a->len, a->dstUva, a->buf, 1);
        gcl_p2p_signal(0, 2);
    }
    return 0;
}

static int gcl_p2p_finish(void) {
    for (unsigned spin=0; spin<4096 && g_p2p_state>0; ++spin) YieldProcessor();
    for (;;) {
        LONG prior = InterlockedCompareExchange(&g_p2p_state, 2, 1);
        if (prior <= 0) return g_p2p_arg.ok;
        LONG waiting = 2;
        if (!WaitOnAddress(&g_p2p_state, &waiting, sizeof(waiting), 100)) {
            DWORD err=GetLastError();
            if (WaitForSingleObject(g_p2p_th, 0) == WAIT_OBJECT_0) return 0;
            if (err!=ERROR_TIMEOUT) Sleep(1);
        }
    }
}

static int gcl_p2p_ensure(void) {
    if (!g_p2p_stg[0]) g_p2p_stg[0] = (uint8_t *)_aligned_malloc(GCL_P2P_CHUNK, 4096);
    if (!g_p2p_stg[1]) g_p2p_stg[1] = (uint8_t *)_aligned_malloc(GCL_P2P_CHUNK, 4096);
    if (!g_p2p_stg[0] || !g_p2p_stg[1]) return -1;
    if (!g_p2p_pinned && g_ndevs > 0) {
        g_p2p_pinned = 1;
        int old_d = g_cur_dev;
        for (int d = 0; d < g_ndevs; d++) {
            g_cur_dev = d;
            (void)cuMemHostRegister_v2(g_p2p_stg[0], GCL_P2P_CHUNK, 0);
            (void)cuMemHostRegister_v2(g_p2p_stg[1], GCL_P2P_CHUNK, 0);
        }
        g_cur_dev = old_d;
    }
    if (!g_p2p_th) {
        g_p2p_arg.stop = 0;
        g_p2p_th = CreateThread(NULL, 0, gcl_p2p_worker, &g_p2p_arg, 0, NULL);
        if (!g_p2p_th) return -1;
    }
    return 0;
}

/* Report only completed transfers, separately for each direction and path. */
static void gcl_peer_stat(int path, int src, int dst, size_t len) {
    static uint64_t calls[3][2][2], bytes[3][2][2];
    if (src > 1 || dst > 1 || !getenv("GCL6_PEER_STATS")) return;
    uint64_t n = ++calls[path][src][dst];
    bytes[path][src][dst] += len;
    if (n <= 3 || !(n & (n-1))) {
        fprintf(stderr, "[peer] %d->%d %s calls=%llu bytes=%llu\n", src, dst,
            path == 0 ? "BAR1" : path == 1 ? "host-UVA" : "host-stage",
            (unsigned long long)n, (unsigned long long)bytes[path][src][dst]);
    }
}
/* Absorb tiny tails into the last pinned chunk. The physical staging
 * allocation stays 8 MiB even when the pipeline stride is smaller. */
static size_t gcl_peer_chunk(size_t remaining, size_t stride, int pinned) {
    return gcl_cuda_rs_peer_chunk(remaining, stride, pinned, GCL_P2P_CHUNK);
}
/* Set while a captured peer copy node replays inside cuGraphLaunch: the
 * destination GPU may be spinning on a flag that only this copy's
 * successors raise, so its queue must not be drained here. */
static __declspec(thread) int g_graph_peer_copy = 0;
static CUresult gcl_cross_copy(gcl_drv_buf *bs, gcl_drv_buf *bd, uint64_t os, uint64_t od, size_t ByteCount) {
    uint32_t peer_base_flags =
        ((g_devs[bs->dev].peer_enabled_mask != 0ULL || g_devs[bd->dev].peer_enabled_mask != 0ULL) ? GCL_RS_PEER_FLG_ACTIVE : 0U) |
        (g_graph_peer_copy ? GCL_RS_PEER_FLG_GRAPH_COPY : 0U) |
        (bd->dev != g_cur_dev ? GCL_RS_PEER_FLG_DST_NE_CUR : 0U);
    gcl_rs_peer_plan_in pin = {
        bd->vram_pa, od, (uint64_t)ByteCount, g_devs[bd->dev].bar1_pa,
        g_devs[bd->dev].bar1_mapped_base, g_devs[bd->dev].bar1_mapped_bytes,
        peer_base_flags, (uint32_t)InterlockedCompareExchange(&g_devs[bd->dev].peer_imported_count, 0, 0), GCL_P2P_CHUNK
    };
    gcl_rs_peer_plan_out pout = {0};
    gcl_cuda_rs_xfer_plan_peer(&pin, &pout);
    int skip_dst_sync = (pout.skip_dst_sync != 0U);
    CUresult r = flush_dev_batch(bs->dev);
    if (!skip_dst_sync && r == CUDA_SUCCESS) r = flush_dev_batch(bd->dev);
    if (r == CUDA_SUCCESS && g_devs[bs->dev].hw_pending) r = sync_dev_hw(bs->dev);
    if (!skip_dst_sync && r == CUDA_SUCCESS && g_devs[bd->dev].hw_pending) r = sync_dev_hw(bd->dev);
    if (r != CUDA_SUCCESS) return r;
    /* Phase 5: Direct BAR1 P2P (GPUDirect) single-hop GPU-to-GPU PCIe DMA when peer BAR1 window covers dst VRAM!
     * Falls back seamlessly to double-buffered host staging if dst VRAM is outside the peer's BAR1 window. */
    if (!g_devs[bd->dev].bar1_win_queried && g_devs[bd->dev].h != INVALID_HANDLE_VALUE) {
        uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_HW_INFO, 1ULL, 0, 0, 0, 0, 0 }, rep[8] = { 0 };
        GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
        DWORD ret = 0;
        g_devs[bd->dev].bar1_win_queried = 1;
        if (gcl_ioctl(g_devs[bd->dev].h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL) && rep[5] == 1ULL) {
            g_devs[bd->dev].bar1_mapped_base = rep[2];
            g_devs[bd->dev].bar1_mapped_bytes = rep[3];
            NLOG("[nvcuda] dev%d BAR1 window: vram_pa=0x%llx len=%llu MiB root=0x%llx diag=0x%llx\n",
                 bd->dev, (unsigned long long)rep[2], (unsigned long long)(rep[3] >> 20),
                 (unsigned long long)rep[4], (unsigned long long)rep[6]);
        } else {
            NLOG("[nvcuda] dev%d BAR1 window inactive: active=%llu diag=0x%llx\n",
                 bd->dev, (unsigned long long)rep[5], (unsigned long long)rep[6]);
        }
    }
    int peer_va_locked = (InterlockedCompareExchange(&g_devs[bd->dev].peer_imported_count, 0, 0) > 0);
    int no_bar1 = (gcl_env_flags() & GCL_ENV_NO_PEER_BAR1) ? 1 : 0;
    pin.dst_bar1_pa = g_devs[bd->dev].bar1_pa;
    pin.dst_bar1_mapped_base = g_devs[bd->dev].bar1_mapped_base;
    pin.dst_bar1_mapped_bytes = g_devs[bd->dev].bar1_mapped_bytes;
    pin.flags = peer_base_flags |
        (peer_va_locked ? GCL_RS_PEER_FLG_VA_LOCKED : 0U) |
        (no_bar1 ? GCL_RS_PEER_FLG_NO_BAR1 : 0U);
    gcl_cuda_rs_xfer_plan_peer(&pin, &pout);
    if (pout.route == GCL_RS_PEER_ROUTE_BAR1_SLIDE) {
        /* Caller gcl_memcpy_peer_devs holds gcl_peer_transfer exclusively. */
        if (!peer_va_locked) {
            for (int dd = 0; dd < g_ndevs; dd++) {
                if (dd != bs->dev && dd != bd->dev && g_ndevs <= 2) continue;
                gcl_drv_dev *ddc = &g_devs[dd];
                CRITICAL_SECTION *dcs = ddc->dev_cs_init ? &ddc->dev_cs : NULL;
                if (dcs) EnterCriticalSection(dcs);
                (void)flush_dev_batch(dd);
                if (ddc->hw_pending) (void)sync_dev_hw(dd);
                if (dcs) LeaveCriticalSection(dcs);
            }
            uint64_t dst_pa = bd->vram_pa + od;
            uint64_t shdr[8] = { GCL6_MAGIC, GCL6_OP_HW_INFO, 2ULL, dst_pa, (uint64_t)ByteCount, 0, 0, 0 }, srep[8] = { 0 };
            GCL6_REQ_PKT spkt = { (uint64_t)(uintptr_t)shdr, 64, 0, (uint64_t)(uintptr_t)srep, 64, 0, 0, 0, 0 };
            DWORD sret = 0;
            if (gcl_ioctl(g_devs[bd->dev].h, IOCTL_GCL6_REQ, &spkt, sizeof(spkt), &spkt, sizeof(spkt), &sret, NULL) && srep[5] == 1ULL) {
                g_devs[bd->dev].bar1_mapped_base = srep[2];
                NLOG("[nvcuda] dev%d BAR1 slide -> 0x%llx (%llu MiB)\n", bd->dev, (unsigned long long)srep[2], (unsigned long long)(srep[3] >> 20));
                pin.dst_bar1_mapped_base = g_devs[bd->dev].bar1_mapped_base;
                gcl_cuda_rs_xfer_plan_peer(&pin, &pout);
            }
        }
    }
    if (pout.route == GCL_RS_PEER_ROUTE_BAR1_DIR) {
        gcl_drv_dev *sd = &g_devs[bs->dev];
        if (!sd->peer_bar1_va[bd->dev]) {
            uint64_t map_len = g_devs[bd->dev].bar1_mapped_bytes;
            uint64_t pva = 0ULL, pbid = 0ULL;
            if (drv_req(sd->h, GCL6_OP_MAP_PEER_BAR1, g_devs[bd->dev].bar1_pa, map_len, NULL, 0, &pva, &pbid) == 0 && pva) {
                sd->peer_bar1_va[bd->dev] = pva;
                sd->peer_bar1_bid[bd->dev] = (uint32_t)pbid;
                NLOG("[nvcuda] Direct BAR1 P2P dev%d->dev%d mapped 0x%llx (%llu MiB)\n",
                     bs->dev, bd->dev, (unsigned long long)pva, (unsigned long long)(map_len >> 20));
            }
        }
        if (sd->peer_bar1_va[bd->dev]) {
            uint64_t peer_dst_va = sd->peer_bar1_va[bd->dev] + pout.bar1_off;
            GCL6_VRAM_XFER xp = { GCL6_MAGIC, bs->id, 5U, os, ByteCount, peer_dst_va, 0 };
            DWORD rp = 0;
            if (gcl_ioctl(sd->h, IOCTL_GCL6_VRAM_XFER, &xp, sizeof(xp), &xp, sizeof(xp), &rp, NULL)) {
                if (xp.rep != ByteCount) return CUDA_ERROR_UNKNOWN;
                gcl_peer_stat(0, bs->dev, bd->dev, ByteCount);
                gcl_prof_inc(GCL_PROF_P2P_KMD_COPIES);
                g_devs[bs->dev].hw_pending = 0;
                g_devs[bs->dev].pending_tag = 0;
                g_devs[bd->dev].um_dirty = 1;
                if (g_devs[bd->dev].um_ready) {
                    volatile uint32_t *dust = (volatile uint32_t *)(uintptr_t)(g_devs[bd->dev].um.sem_va + 0x100);
                    InterlockedOr((volatile LONG *)&dust[4], 2); /* Invalidate dst GPU L1/L2 after peer BAR1 write */
                }
                return CUDA_SUCCESS;
            }
        }
    }
    if (gcl_p2p_ensure() != 0) return CUDA_ERROR_OUT_OF_MEMORY;
    CUresult rc = CUDA_SUCCESS;
    uint64_t src_uva0 = find_uva_va(g_p2p_stg[0], GCL_P2P_CHUNK, bs->dev);
    uint64_t dst_uva0 = find_uva_va(g_p2p_stg[0], GCL_P2P_CHUNK, bd->dev);
    uint64_t src_uva1 = find_uva_va(g_p2p_stg[1], GCL_P2P_CHUNK, bs->dev);
    uint64_t dst_uva1 = find_uva_va(g_p2p_stg[1], GCL_P2P_CHUNK, bd->dev);
    pin.flags |= GCL_RS_PEER_FLG_NO_BAR1 |
        (src_uva0 ? GCL_RS_PEER_FLG_SRC_UVA0 : 0U) |
        (dst_uva0 ? GCL_RS_PEER_FLG_DST_UVA0 : 0U) |
        (src_uva1 ? GCL_RS_PEER_FLG_SRC_UVA1 : 0U) |
        (dst_uva1 ? GCL_RS_PEER_FLG_DST_UVA1 : 0U);
    gcl_cuda_rs_xfer_plan_peer(&pin, &pout);
    size_t chunk = (size_t)pout.chunk_bytes;
    int use_uva = (pout.use_uva != 0U);
    if (pout.single_shot) {
        if (!gcl_p2p_leg(bs->dev, g_devs[bs->dev].h, bs->id, bs->va, os, ByteCount,
                         use_uva ? src_uva0 : 0, g_p2p_stg[0], 0) ||
            !gcl_p2p_leg(bd->dev, g_devs[bd->dev].h, bd->id, bd->va, od, ByteCount,
                         use_uva ? dst_uva0 : 0, g_p2p_stg[0], 1))
            return CUDA_ERROR_UNKNOWN;
        gcl_peer_stat(use_uva ? 1 : 2, bs->dev, bd->dev, ByteCount);
        gcl_prof_inc(GCL_PROF_P2P_KMD_COPIES);
        return CUDA_SUCCESS;
    }
    size_t done = 0;
    int cur = 0, inflight = 0;
    while (done < ByteCount) {
        size_t ch = gcl_peer_chunk(ByteCount - done, chunk, use_uva);
        uint64_t su = cur ? src_uva1 : src_uva0;
        uint64_t du = cur ? dst_uva1 : dst_uva0;
        if (!gcl_p2p_leg(bs->dev, g_devs[bs->dev].h, bs->id, bs->va, os + done, ch,
                         use_uva ? su : 0, g_p2p_stg[cur], 0)) {
            rc = CUDA_ERROR_UNKNOWN; break;
        }
        if (inflight) {
            inflight = 0;
            if (!gcl_p2p_finish()) { rc = CUDA_ERROR_UNKNOWN; break; }
        }
        /* No next read to overlap with the last write. Avoid handing
         * this block to the worker only to wait for it immediately. */
        if (ch == ByteCount - done) {
            if (!gcl_p2p_leg(bd->dev, g_devs[bd->dev].h, bd->id, bd->va, od + done, ch,
                             use_uva ? du : 0, g_p2p_stg[cur], 1))
                rc = CUDA_ERROR_UNKNOWN;
            break;
        }
        g_p2p_arg.hDst = g_devs[bd->dev].h;
        g_p2p_arg.dstDev = bd->dev;
        g_p2p_arg.dstId = bd->id;
        g_p2p_arg.dstBase = bd->va;
        g_p2p_arg.dstOff = od + done;
        g_p2p_arg.buf = g_p2p_stg[cur];
        g_p2p_arg.dstUva = use_uva ? du : 0ULL;
        g_p2p_arg.len = ch;
        g_p2p_arg.ok = 0;
        gcl_p2p_signal(1, -1);
        inflight = 1;
        done += ch;
        cur ^= 1;
    }
    if (inflight && !gcl_p2p_finish()) rc = CUDA_ERROR_UNKNOWN;
    if (rc == CUDA_SUCCESS) {
        gcl_peer_stat(use_uva ? 1 : 2, bs->dev, bd->dev, ByteCount);
        gcl_prof_inc(GCL_PROF_P2P_KMD_COPIES);
    }
    return rc;
}
static CUresult gcl_memcpy_peer_devs(CUdeviceptr dstDevice, int dstDev, CUdeviceptr srcDevice, int srcDev, size_t ByteCount) {
    if (!ByteCount) return CUDA_SUCCESS;
    uint64_t os = 0, od = 0;
    gcl_drv_buf *bs = (srcDev >= 0) ? find_buf_dev(srcDevice, srcDev, &os) : find_buf_cur_first(srcDevice, &os);
    gcl_drv_buf *bd = (dstDev >= 0) ? find_buf_dev(dstDevice, dstDev, &od) : find_buf_cur_first(dstDevice, &od);
    if (!bs || !bd || os > bs->len || od > bd->len ||
        ByteCount > bs->len - os || ByteCount > bd->len - od) return CUDA_ERROR_INVALID_VALUE;
    if (bs->dev != bd->dev) {
        /* Both staging buffers, events and the worker request are process-wide. */
        AcquireSRWLockExclusive(&gcl_peer_transfer);
        CUresult r = gcl_cross_copy(bs, bd, os, od, ByteCount);
        ReleaseSRWLockExclusive(&gcl_peer_transfer);
        return r;
    }
    if (ByteCount < 16 || (ByteCount & 15) != 0 || (srcDevice & 15) != 0 || (dstDevice & 15) != 0) {
        if (g_devs[bs->dev].nbatch) flush_dev_batch(bs->dev);
        if (bd->dev != bs->dev && g_devs[bd->dev].nbatch) flush_dev_batch(bd->dev);
    }
    if (bs->dev == bd->dev) {
        if (gcl_cuda_rs_copy_sass_supported(g_devs[bs->dev].boot0) &&
            ByteCount >= 16 && (ByteCount & 15) == 0 && (srcDevice & 15) == 0 && (dstDevice & 15) == 0) {
            gcl_drv_dev *dc = &g_devs[bs->dev];
            int p_dev_cs = dc->dev_cs_init;
            if (p_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
            if (dc->d2d_q_cnt) { CUresult dr = flush_dev_d2d_q(bs->dev); if (dr != CUDA_SUCCESS) { if (p_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return dr; } }
            if (dc->w32_cnt) { CUresult wr = flush_dev_w32_why(bs->dev, 2); if (wr != CUDA_SUCCESS) { if (p_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return wr; } }
            if (dc->nbatch >= (GCL_MAX_BATCH / 2U)) {
                CUresult r = flush_dev_batch(bs->dev);
                if (r != CUDA_SUCCESS) { if (p_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return r; }
            }
            uint32_t bidx = dc->nbatch++;
            GCL6_LAUNCH_EX *ex = &dc->batch[bidx];
            dc->batch_code_va[bidx] = 0ULL;
            dc->batch_code_bytes[bidx] = 0U;
            dc->batch_cb2_va[bidx] = 0ULL;
            dc->batch_cb2_sz[bidx] = 0U;
            dc->batch_cb3_va[bidx] = 0ULL;
            dc->batch_cb3_sz[bidx] = 0U;
            dc->batch_cb4_va[bidx] = 0ULL;
            dc->batch_cb4_sz[bidx] = 0U;
            dc->batch_ext_cb_va[bidx] = 0ULL;
            dc->batch_ext_cb_sz[bidx] = 0U;
            dc->batch_ext_cb_slot[bidx] = -1;
            uint64_t nVec = ByteCount / 16ULL;
            uint32_t blocks = (uint32_t)((nVec + 255ULL) / 256ULL);
            uint32_t n32 = (uint32_t)nVec;
            uint64_t sVa = (uint64_t)srcDevice, dVa = (uint64_t)dstDevice;
            if (blocks > 4096U) blocks = 4096U;
            if (blocks == 0U) blocks = 1U;
            ex->magic = GCL6_MAGIC;
            ex->grid[0] = blocks; ex->grid[1] = 1U; ex->grid[2] = 1U;
            ex->block[0] = 256U; ex->block[1] = 1U; ex->block[2] = 1U;
            ex->shared_bytes = 0U; ex->regs = 0U; ex->lmem_bytes = 0U; ex->buf_count = 0U;
            ex->prog_id = 0xFFFFU;
            ex->param_bytes = 20U;
            memcpy(ex->params + 0, &sVa, 8);
            memcpy(ex->params + 8, &dVa, 8);
            memcpy(ex->params + 16, &n32, 4);
            InterlockedIncrement(&g_any_batch);
            if (p_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
            return CUDA_SUCCESS;
        }
        /* Universal unaligned or <16-byte same-device D2D via batched NVC7B5 CE DMA (zero CPU bounce!) */
        if (ByteCount <= 0xFFFFFFFFULL && !(gcl_env_flags() & GCL_ENV_NO_D2D_Q)) {
            gcl_drv_dev *dc = &g_devs[bs->dev];
            CRITICAL_SECTION *cs = dc->dev_cs_init ? &dc->dev_cs : &g_um_cs;
            EnterCriticalSection(cs);
            CUresult r = CUDA_SUCCESS;
            if (dc->nbatch) r = flush_dev_batch(bs->dev);
            if (r == CUDA_SUCCESS && dc->w32_cnt) r = flush_dev_w32_why(bs->dev, 2);
            if (r == CUDA_SUCCESS && dc->d2d_q_cnt >= 512U) r = flush_dev_d2d_q(bs->dev);
            if (r == CUDA_SUCCESS) {
                uint32_t idx = dc->d2d_q_cnt;
                dc->d2d_q_bid = bs->id;
                dc->d2d_q[idx].src_va = (uint64_t)srcDevice;
                dc->d2d_q[idx].dst_va = (uint64_t)dstDevice;
                dc->d2d_q[idx].len = (uint32_t)ByteCount;
                dc->d2d_q[idx].pad = 0U;
                dc->d2d_q_cnt = idx + 1U;
                if (dc->d2d_q_cnt >= 512U) r = flush_dev_d2d_q(bs->dev);
            }
            LeaveCriticalSection(cs);
            return r;
        }
        {
            uint8_t stg[4096];
            size_t done = 0;
            while (done < ByteCount) {
                size_t ch = ((ByteCount - done) > sizeof(stg)) ? sizeof(stg) : (ByteCount - done);
                CUresult r1 = cuMemcpyDtoH_v2(stg, srcDevice + done, ch);
                if (r1 != CUDA_SUCCESS) return r1;
                CUresult r2 = cuMemcpyHtoD_v2(dstDevice + done, stg, ch);
                if (r2 != CUDA_SUCCESS) return r2;
                done += ch;
            }
            return CUDA_SUCCESS;
        }
    }
    return CUDA_ERROR_INVALID_VALUE;
}
DLLEXPORT CUresult cuMemcpyDtoD_v2(CUdeviceptr dstDevice, CUdeviceptr srcDevice, size_t ByteCount) {
    watch_va_init();
    if (g_watch_va && ((dstDevice <= g_watch_va + 0x100 && dstDevice + ByteCount > g_watch_va - 0x100) ||
                       (srcDevice <= g_watch_va + 0x100 && srcDevice + ByteCount > g_watch_va - 0x100))) {
        fprintf(stderr, "[WVA D2D] dst=%llx src=%llx n=%zu\n", (unsigned long long)dstDevice, (unsigned long long)srcDevice, ByteCount);
        fflush(stderr);
    }
    return gcl_memcpy_peer_devs(dstDevice, -1, srcDevice, -1, ByteCount);
}
static __declspec(thread) int g_capturing = 0;
static volatile LONG64 g_capture_seq = 0;
static __declspec(thread) uint64_t g_capture_id;
static CUresult gcl_capture_peer(CUdeviceptr d, int dst, CUdeviceptr s, int src, size_t n, CUstream stream);
static int gcl_is_capturing(CUstream stream);
static void gcl_capture_push_aux(uint8_t kind, uint8_t uc, uint64_t dst, uint64_t src, size_t len, int dev, CUstream hStream);
static int gcl_capture_push_ext_event(uint8_t kind, CUevent hEvent, int dev, CUstream hStream, uint32_t *out_idx);
static void gcl_capture_push_aux32(uint8_t kind, uint32_t val32, uint64_t dst, uint64_t src, size_t len, int dev, CUstream hStream);
static void gcl_capture_push_memset2d(uint8_t kind, uint32_t val32, uint64_t dst, size_t pitch, size_t width, size_t height, int dev, CUstream hStream);
static CUresult gcl_capture_push_h2d_snapshot(uint64_t dst, const void *src, size_t len, int dev, CUstream hStream);
DLLEXPORT CUresult cuMemHostRegister_v2(void *p, size_t bytesize, unsigned int flags);
static void gcl_h2d_ring_ensure(int dev) {
    gcl_drv_dev *dc = &g_devs[dev];
    if (!dc->h2d_ring_tried) {
        EnterCriticalSection(&g_cs);
        if (!dc->h2d_ring_tried) {
            void *mem = _aligned_malloc(GCL_H2D_RING_TOTAL, 4096);
            if (mem) {
                memset((uint8_t *)mem + 2U * GCL_H2D_RING_BANK, 0, GCL_H2D_ZERO_BYTES);
                if (gcl_pin_uva_on_dev(dev, mem, GCL_H2D_RING_TOTAL, 0) == CUDA_SUCCESS) {
                    uint64_t va = find_uva_va(mem, GCL_H2D_RING_TOTAL, dev);
                    if (va) {
                        dc->h2d_ring_host = (uint8_t *)mem;
                        dc->h2d_ring_va = va;
                        dc->h2d_ring_bank = 0U;
                        dc->h2d_ring_off = 0U;
                    } else {
                        _aligned_free(mem);
                    }
                } else {
                    _aligned_free(mem);
                }
            }
            dc->h2d_ring_tried = 1;
        }
        LeaveCriticalSection(&g_cs);
    }
}
static void gcl_d2h_stg_ensure(int dev) {
    gcl_drv_dev *dc = &g_devs[dev];
    if (!dc->d2h_stg_tried) {
        EnterCriticalSection(&g_cs);
        if (!dc->d2h_stg_tried) {
            void *mem = _aligned_malloc(GCL_D2H_STG_BYTES, 4096);
            if (mem) {
                if (gcl_pin_uva_on_dev(dev, mem, GCL_D2H_STG_BYTES, 0) == CUDA_SUCCESS) {
                    uint64_t va = find_uva_va(mem, GCL_D2H_STG_BYTES, dev);
                    if (va) {
                        dc->d2h_stg_host = (uint8_t *)mem;
                        dc->d2h_stg_va = va;
                    } else {
                        _aligned_free(mem);
                    }
                } else {
                    _aligned_free(mem);
                }
            }
            dc->d2h_stg_tried = 1;
        }
        LeaveCriticalSection(&g_cs);
    }
}
#define GCL_STG2D_MAX_BYTES (64ULL << 20)
DLLEXPORT CUresult cuMemHostUnregister(void *p);
static void gcl_stg2d_ensure(int dev, size_t need_bytes) {
    if (dev < 0 || dev >= g_ndevs || !need_bytes) return;
    if (need_bytes > (size_t)GCL_STG2D_MAX_BYTES) need_bytes = (size_t)GCL_STG2D_MAX_BYTES;
    size_t target = (need_bytes + 65535U) & ~(size_t)65535U;
    if (target < (4U << 20)) target = (4U << 20);
    if (target > (size_t)GCL_STG2D_MAX_BYTES) target = (size_t)GCL_STG2D_MAX_BYTES;
    gcl_drv_dev *dc = &g_devs[dev];
    int use_dev_cs = dc->dev_cs_init;
    if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
    int ready = (dc->stg2d_host != NULL && dc->stg2d_pinned && dc->stg2d_cap >= target);
    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
    if (ready) return;
    /* Allocate and pin outside dev_cs so lock order is never dev_cs -> g_cs. */
    void *new_mem = VirtualAlloc(NULL, target, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (!new_mem) return;
    uint64_t new_va = 0ULL;
    int new_pinned = 0;
    if (gcl_pin_uva_on_dev(dev, new_mem, target, 0) == CUDA_SUCCESS) {
        new_va = find_uva_va(new_mem, target, dev);
        if (new_va) new_pinned = 1;
    }
    void *drop_mem = NULL;
    int drop_pinned = 0;
    if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
    if (!dc->stg2d_host || dc->stg2d_cap < target || (!dc->stg2d_pinned && new_pinned)) {
        drop_mem = dc->stg2d_host;
        drop_pinned = dc->stg2d_pinned;
        dc->stg2d_host = (uint8_t *)new_mem;
        dc->stg2d_va = new_va;
        dc->stg2d_cap = target;
        dc->stg2d_pinned = new_pinned;
    } else {
        drop_mem = new_mem;
        drop_pinned = new_pinned;
    }
    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
    if (drop_mem) {
        if (!drop_pinned || cuMemHostUnregister(drop_mem) == CUDA_SUCCESS) {
            VirtualFree(drop_mem, 0, MEM_RELEASE);
        }
    }
}
static uint64_t gcl_h2d_ring_snapshot_bank(int dev, const void *src, size_t n, uint32_t *out_bank) {
    gcl_drv_dev *dc = &g_devs[dev];
    if (out_bank) *out_bank = 0xFFFFFFFFU;
    if (n == 0U || n > GCL_H2D_RING_BANK) return 0ULL;
    gcl_h2d_ring_ensure(dev);
    int use_dev_cs = dc->dev_cs_init;
    if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
    if (!dc->h2d_ring_host || !dc->h2d_ring_va) {
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return 0ULL;
    }
    uint32_t sem_cur = (dc->um_ready && dc->um.sem_va) ? *(volatile uint32_t *)(uintptr_t)dc->um.sem_va : 0U;
    gcl_rs_h2d_ring_alloc_in pin = {
        dc->h2d_ring_bank,
        dc->h2d_ring_off,
        (uint32_t)GCL_H2D_RING_BANK,
        (dc->um_ready ? GCL_RS_H2D_RING_FLG_UM_READY : 0U) |
        ((dc->um_ready && dc->um.sem_va) ? GCL_RS_H2D_RING_FLG_HAS_SEM : 0U) |
        (out_bank != NULL ? GCL_RS_H2D_RING_FLG_TRACK_BANK : 0U),
        (uint64_t)n,
        { dc->h2d_ring_ce2_tag[0], dc->h2d_ring_ce2_tag[1] },
        { dc->h2d_ring_gr_tag[0], dc->h2d_ring_gr_tag[1] },
        sem_cur,
        0U
    };
    gcl_rs_h2d_ring_alloc_out pout = {0};
    if (!gcl_cuda_rs_h2d_ring_plan_alloc(&pin, &pout) || !pout.ok) {
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return 0ULL;
    }
    if (pout.wrapped) {
        uint32_t next_bank = pout.bank;
        if (pout.wait_ce2_tag != 0U) {
            if (gcl_wait_ce2_tag(dc, pout.wait_ce2_tag) != CUDA_SUCCESS) {
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                return 0ULL;
            }
            dc->h2d_ring_ce2_tag[next_bank] = 0U;
        }
        if (pout.need_gr_sync != GCL_RS_H2D_RING_SYNC_NONE) {
            if (dc->nbatch) {
                if (flush_dev_batch(dev) != CUDA_SUCCESS) {
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                    return 0ULL;
                }
            }
            if (dc->hw_pending) {
                g_sync_why = (pout.need_gr_sync == GCL_RS_H2D_RING_SYNC_GR_TAG) ? "h2d_ring_wrap_gr" : "h2d_ring_wrap";
                sync_dev_hw(dev);
            }
        }
        if (pout.clear_gr_tag) {
            dc->h2d_ring_gr_tag[next_bank] = 0U;
        }
        dc->h2d_ring_bank = next_bank;
        dc->h2d_ring_off = 0U;
        if (pout.invalidate_l1_l2) {
            volatile uint32_t *ust = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
            InterlockedOr((volatile LONG *)&ust[4], 2); /* Invalidate L1/L2 on GPU before reusing wrapped bank */
        }
    }
    size_t rel = (size_t)pout.rel_offset;
    memcpy(dc->h2d_ring_host + rel, src, n);
    _mm_sfence();
    dc->h2d_ring_off = pout.next_off;
    if (out_bank) *out_bank = pout.bank;
    uint64_t ret_va = dc->h2d_ring_va + (uint64_t)rel;
    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
    return ret_va;
}
static uint64_t gcl_h2d_ring_snapshot(int dev, const void *src, size_t n) {
    return gcl_h2d_ring_snapshot_bank(dev, src, n, NULL);
}

static CUresult gcl_queue_d2d_batch_st(int dev, uint64_t sVa, uint64_t dVa, size_t ByteCount, CUstream st) {
    if (!ByteCount || sVa == dVa) return CUDA_SUCCESS;
    if (dVa > UINT64_MAX - ByteCount || sVa > UINT64_MAX - ByteCount) return CUDA_ERROR_INVALID_VALUE;
    if (!gcl_cuda_rs_copy_sass_supported(g_devs[dev].boot0) ||
        (dVa < sVa + ByteCount && sVa < dVa + ByteCount)) {
        return cuMemcpyDtoD_v2((CUdeviceptr)dVa, (CUdeviceptr)sVa, ByteCount);
    }
    gcl_drv_dev *dc = &g_devs[dev];
    int use_dev_cs = dc->dev_cs_init;
    if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
    if (dc->d2d_q_cnt) { CUresult r = flush_dev_d2d_q(dev); if (r != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return r; } }
    if (dc->w32_cnt) { CUresult r = flush_dev_w32_why(dev, 3); if (r != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return r; } }
    if (dc->nbatch >= (GCL_MAX_BATCH / 2U)) {
        CUresult r = flush_dev_batch(dev);
        if (r != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return r; }
    }
    uint32_t bidx = dc->nbatch++;
    GCL6_LAUNCH_EX *ex = &dc->batch[bidx];
    dc->batch_stream[bidx] = gcl_is_stream(st) ? st : NULL;
    dc->batch_code_va[bidx] = 0ULL;
    dc->batch_code_bytes[bidx] = 0U;
    dc->batch_cb2_va[bidx] = 0ULL;
    dc->batch_cb2_sz[bidx] = 0U;
    dc->batch_cb3_va[bidx] = 0ULL;
    dc->batch_cb3_sz[bidx] = 0U;
    dc->batch_cb4_va[bidx] = 0ULL;
    dc->batch_cb4_sz[bidx] = 0U;
    dc->batch_ext_cb_va[bidx] = 0ULL;
    dc->batch_ext_cb_sz[bidx] = 0U;
    dc->batch_ext_cb_slot[bidx] = -1;
    uint64_t nVec = ByteCount / 16ULL;
    uint32_t blocks = (uint32_t)((nVec + 255ULL) / 256ULL);
    uint32_t n32 = (uint32_t)nVec;
    if (blocks > 4096U) blocks = 4096U;
    if (blocks == 0U) blocks = 1U;
    ex->magic = GCL6_MAGIC;
    ex->grid[0] = blocks; ex->grid[1] = 1U; ex->grid[2] = 1U;
    ex->block[0] = 256U; ex->block[1] = 1U; ex->block[2] = 1U;
    ex->shared_bytes = 0U; ex->regs = 0U; ex->lmem_bytes = 0U; ex->buf_count = 0U;
    ex->prog_id = 0xFFFFU;
    ex->param_bytes = 20U;
    memcpy(ex->params + 0, &sVa, 8);
    memcpy(ex->params + 8, &dVa, 8);
    memcpy(ex->params + 16, &n32, 4);
    dc->um_dirty = 1;
    InterlockedIncrement(&g_any_batch);
    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
    return CUDA_SUCCESS;
}
static inline CUresult gcl_queue_d2d_batch(int dev, uint64_t sVa, uint64_t dVa, size_t ByteCount) {
    return gcl_queue_d2d_batch_st(dev, sVa, dVa, ByteCount, NULL);
}

static CUresult gcl_wait_owner(int dev);
static void gcl_note_host_write(gcl_drv_dev *dc, void *ptr, size_t n) {
    uintptr_t lo=(uintptr_t)ptr, hi=lo+n;
    if (!dc->d2h_end || lo<dc->d2h_first) dc->d2h_first=lo;
    if (hi>dc->d2h_end) dc->d2h_end=hi;
}
/* A CPU snapshot cannot read the result of a queued device write yet.
 * Include subranges, and keep disjoint host transfers asynchronous. */
static CUresult gcl_wait_host_source(int dev,const void *ptr,size_t n) {
    gcl_drv_dev *dc=&g_devs[dev];
    if (!dc->d2h_end) return CUDA_SUCCESS;
    CRITICAL_SECTION *cs=dc->dev_cs_init ? &dc->dev_cs : (g_cs_init ? &g_um_cs : NULL);
    if (cs) EnterCriticalSection(cs);
    uintptr_t lo=(uintptr_t)ptr;
    CUresult rc=CUDA_SUCCESS;
    if (lo<dc->d2h_end && (lo>=dc->d2h_first || n>dc->d2h_first-lo) &&
        (dc->hw_pending || dc->nbatch || dc->d2d_q_cnt))
        rc=gcl_wait_owner(dev);
    else if (!dc->hw_pending && !dc->nbatch && !dc->d2d_q_cnt)
        dc->d2h_first=dc->d2h_end=0;
    if (cs) LeaveCriticalSection(cs);
    return rc;
}
/* Wait for any device with an in-flight async D2H write overlapping [ptr, ptr+n).
 * Required when peer_sem defers cross-device cuStreamWaitEvent to the GPU channel
 * while a subsequent HtoDAsync/HtoD reads host memory on the CPU or CE2 immediately. */
static CUresult gcl_wait_host_source_all(const void *ptr, size_t n) {
    for (int d = 0; d < g_ndevs; d++) {
        if (!g_devs[d].d2h_end) continue;
        CUresult rc = gcl_wait_host_source(d, ptr, n);
        if (rc != CUDA_SUCCESS) return rc;
    }
    return CUDA_SUCCESS;
}
static CUresult cuMemcpyHtoDAsync_v2_impl(CUdeviceptr d, const void *s, size_t n, CUstream st);
DLLEXPORT CUresult cuMemcpyHtoDAsync_v2(CUdeviceptr d, const void *s, size_t n, CUstream st) {
    if (!qpc_prof_on()) return cuMemcpyHtoDAsync_v2_impl(d, s, n, st);
    LONG64 t0 = qp_now();
    CUresult r = cuMemcpyHtoDAsync_v2_impl(d, s, n, st);
    InterlockedIncrement64(&g_qp_h2da_cnt);
    InterlockedAdd64(&g_qp_h2da_bytes, (LONG64)n);
    InterlockedAdd64(&g_qp_h2da_ticks, qp_now() - t0);
    return r;
}
static CUresult cuMemcpyHtoDAsync_v2_impl(CUdeviceptr d, const void *s, size_t n, CUstream st) {
    watch_va_xfer("H2DA", (uint64_t)d, s, n);
    if (gcl_is_capturing(st)) return gcl_capture_push_h2d_snapshot((uint64_t)d, s, n, g_cur_dev, st);
    if (n) {
        void *real_s = (void *)s;
        (void)find_uva_any(s, n, g_cur_dev, &real_s);
        if (real_s != s) s = real_s;
    }
    if (n && g_ndevs>0) {
        CUresult wait_rc=gcl_wait_host_source_all(s,n);
        if (wait_rc!=CUDA_SUCCESS) return wait_rc;
    }
    if (n >= 4) {
        uint64_t off = 0;
        gcl_drv_buf *b = find_buf_cur_first(d, &off);
        if (b) {
            gcl_drv_dev *dc = &g_devs[b->dev];
            int ce2_um_top = (dc->um_ready && ((((volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100))[19] & 1U) != 0U));
            int ce2_live_top = (ce2_um_top || (!dc->um_ready && dc->is_wddm && dc->ce2_ready));
            uint64_t uva = (n >= 16 && (ce2_live_top || (((uintptr_t)s) & 15) == 0)) ? find_uva_any(s, n, b->dev, NULL) : 0ULL;
            gcl_rs_h2da_plan_in pin = {
                (uint64_t)d, (uint64_t)(uintptr_t)s, (uint64_t)n, uva,
                (uint64_t)(uintptr_t)st, dc->last_gr_stream,
                (gcl_w32_on() ? GCL_RS_H2DA_FLG_W32_ON : 0U) |
                (dc->um_ready ? GCL_RS_H2DA_FLG_UM_READY : 0U) |
                (dc->um.push_va != 0ULL ? GCL_RS_H2DA_FLG_PUSH_VA : 0U) |
                (ce2_live_top ? GCL_RS_H2DA_FLG_CE2_LIVE : 0U) |
                (dc->hw_pending ? GCL_RS_H2DA_FLG_HW_PENDING : 0U) |
                (dc->gr_multi_stream ? GCL_RS_H2DA_FLG_GR_MULTI : 0U) |
                (dc->gr_all_nonblocking ? GCL_RS_H2DA_FLG_GR_ALL_NB : 0U),
                (uint32_t)GCL_H2D_RING_BANK
            };
            gcl_rs_h2da_plan_out pout = {0};
            gcl_cuda_rs_xfer_plan_h2d_async(&pin, &pout);
            if (pout.route == GCL_RS_H2DA_ROUTE_W32) {
                int use_dev_cs = dc->dev_cs_init;
                if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
                if (dc->nbatch) { CUresult r = flush_dev_batch(b->dev); if (r != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return r; } }
                if (dc->d2d_q_cnt) { CUresult r = flush_dev_d2d_q(b->dev); if (r != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return r; } }
                uint32_t nw32 = (uint32_t)(n / 4);
                gcl_rs_w32_append_plan wplan = {0};
                if (gcl_cuda_rs_w32_plan_append(dc->w32_cnt, nw32, 128U, &wplan) && wplan.ok) {
                    if (wplan.flush_before) {
                        CUresult r = flush_dev_w32_why(b->dev, 5);
                        if (r != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return r; }
                    }
                    uint32_t base_idx = wplan.start_idx;
                    for (uint32_t k = 0; k < nw32; k++) {
                        uint32_t v = 0;
                        memcpy(&v, (const uint8_t *)s + k * 4U, 4);
                        dc->w32_va[base_idx + k] = (uint64_t)d + k * 4ULL;
                        dc->w32_val[base_idx + k] = v;
                    }
                    dc->w32_cnt = wplan.new_cnt;
                    gcl_prof_inc(GCL_PROF_H2D_UM_COPIES);
                    CUresult wr = wplan.flush_after ? flush_dev_w32_why(b->dev, 5) : CUDA_SUCCESS;
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                    return wr;
                }
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                return CUDA_ERROR_INVALID_VALUE;
            }
            if (pout.route == GCL_RS_H2DA_ROUTE_CE2_UVA) {
                /* Route large >= 64 KiB (or non-16B-aligned with CE2) pinned UVA H2D through Hardware Copy Engine (NVC7B5) */
                int use_dev_cs = dc->dev_cs_init;
                if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
                /* Do not submit a DMA past a failed prerequisite. */
                CUresult prior = CUDA_SUCCESS;
                if (dc->d2d_q_cnt) prior = flush_dev_d2d_q(b->dev);
                if (prior == CUDA_SUCCESS && dc->w32_cnt) prior = flush_dev_w32_why(b->dev, 3);
                if (prior == CUDA_SUCCESS && dc->nbatch) prior = flush_dev_batch(b->dev);
                if (prior != CUDA_SUCCESS) {
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs);
                    else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                    return prior;
                }
                /* Same-stream, default-stream, or multi-stream pending GR0 must wait before async CE2 H2D. */
                int independent = gcl_independent_graph(dc, st);
                int strm_gr_done = (!independent && gcl_stream_gr_done(dc, st)) ? 1 : 0;
                if (strm_gr_done) independent = 1;
                gcl_rs_h2da_plan_in pin2 = pin;
                pin2.last_gr_stream = dc->last_gr_stream;
                pin2.flags = (pin2.flags & ~(GCL_RS_H2DA_FLG_W32_ON | GCL_RS_H2DA_FLG_HW_PENDING | GCL_RS_H2DA_FLG_GR_MULTI | GCL_RS_H2DA_FLG_INDEPENDENT | GCL_RS_H2DA_FLG_STRM_GR_DONE)) |
                    (dc->hw_pending ? GCL_RS_H2DA_FLG_HW_PENDING : 0U) |
                    (dc->gr_multi_stream ? GCL_RS_H2DA_FLG_GR_MULTI : 0U) |
                    (independent ? GCL_RS_H2DA_FLG_INDEPENDENT : 0U) |
                    (strm_gr_done ? GCL_RS_H2DA_FLG_STRM_GR_DONE : 0U);
                gcl_rs_h2da_plan_out pout2 = {0};
                gcl_cuda_rs_xfer_plan_h2d_async(&pin2, &pout2);
                if (pout2.need_gr_sync) {
                    g_sync_why = "h2d_uva_async";
                    CUresult wait_rc = sync_dev_hw(b->dev);
                    if (wait_rc != CUDA_SUCCESS) {
                        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                        return wait_rc;
                    }
                }
                GCL6_VRAM_XFER xf = { GCL6_MAGIC, b->id, 7U, off, n, uva, 0 };
                DWORD ret = 0;
                if (gcl_ioctl(dc->h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL) && xf.rep == n) {
                    dc->hw_pending = 1;
                    int using_ce2 = ce2_live_top;
                    if (!using_ce2) dc->pending_tag = (uint32_t)xf.offset;
                    if (independent && using_ce2 && xf.offset) {
                        dc->ce_upload_stream = (uint64_t)(uintptr_t)st;
                        dc->ce_upload_tag = (uint32_t)xf.offset;
                    }
                    gcl_prof_inc(GCL_PROF_H2D_KMD_COPIES);
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                    return CUDA_SUCCESS;
                }
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
            }
            if (pout.route == GCL_RS_H2DA_ROUTE_RING_CE2 || pout.route == GCL_RS_H2DA_ROUTE_RING_BATCH ||
                (pout.route == GCL_RS_H2DA_ROUTE_CE2_UVA && (pout.can_fallback_batch || (ce2_live_top && n <= GCL_H2D_RING_BANK)))) {
                gcl_h2d_ring_ensure(b->dev);
                int use_dev_cs = dc->dev_cs_init;
                if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
                int ce2_live = (dc->um_ready && ((((volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100))[19] & 1U) != 0U));
                gcl_rs_h2da_plan_in pin_r = {
                    (uint64_t)d, (uint64_t)(uintptr_t)s, (uint64_t)n, 0ULL,
                    (uint64_t)(uintptr_t)st, dc->last_gr_stream,
                    (dc->um_ready ? GCL_RS_H2DA_FLG_UM_READY : 0U) |
                    (dc->um.push_va != 0ULL ? GCL_RS_H2DA_FLG_PUSH_VA : 0U) |
                    (ce2_live ? GCL_RS_H2DA_FLG_CE2_LIVE : 0U) |
                    (dc->hw_pending ? GCL_RS_H2DA_FLG_HW_PENDING : 0U) |
                    (dc->gr_multi_stream ? GCL_RS_H2DA_FLG_GR_MULTI : 0U) |
                    (dc->gr_all_nonblocking ? GCL_RS_H2DA_FLG_GR_ALL_NB : 0U),
                    (uint32_t)GCL_H2D_RING_BANK
                };
                gcl_rs_h2da_plan_out pout_r = {0};
                gcl_cuda_rs_xfer_plan_h2d_async(&pin_r, &pout_r);
                if (dc->um_ready && pout_r.route == GCL_RS_H2DA_ROUTE_RING_CE2) {
                    uint32_t used_bank = 0xFFFFFFFFU;
                    uint64_t snap_va = gcl_h2d_ring_snapshot_bank(b->dev, s, n, &used_bank);
                    if (snap_va) {
                        GCL6_VRAM_XFER xf = { GCL6_MAGIC, b->id, 7U, off, n, snap_va, 0 };
                        DWORD ret = 0;
                        if (gcl_ioctl(dc->h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL) && xf.rep == n) {
                            if (used_bank < 2U) dc->h2d_ring_ce2_tag[used_bank] = (uint32_t)xf.offset;
                            if (gcl_independent_graph(dc, st) && xf.offset) {
                                dc->ce_upload_stream = (uint64_t)(uintptr_t)st;
                                dc->ce_upload_tag = (uint32_t)xf.offset;
                            }
                            gcl_prof_inc(GCL_PROF_H2D_KMD_COPIES);
                            if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                            return CUDA_SUCCESS;
                        }
                    }
                }
                if (dc->um_ready && (pout_r.route == GCL_RS_H2DA_ROUTE_RING_BATCH ||
                    (pout_r.route == GCL_RS_H2DA_ROUTE_RING_CE2 && pout_r.can_fallback_batch))) {
                    /* Flush prior queued ops, snapshot small async H2D into pinned UVA ring,
                     * invalidate L1/L2, and complete via zero-IOCTL UM GPFIFO (+ w32 for trailing 4/8/12B). */
                    if (dc->d2d_q_cnt) { CUresult r = flush_dev_d2d_q(b->dev); if (r != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return r; } }
                    if (dc->w32_cnt) { CUresult r = flush_dev_w32_why(b->dev, 3); if (r != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return r; } }
                    uint32_t used_bank = 0xFFFFFFFFU;
                    uint64_t snap_va = gcl_h2d_ring_snapshot_bank(b->dev, s, n, &used_bank);
                    if (!snap_va) {
                        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                        return cuMemcpyHtoD_v2(d, s, n);
                    }
                    if (dc->um_ready) {
                        volatile uint32_t *ust = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
                        InterlockedOr((volatile LONG *)&ust[4], 2);
                    }
                    InterlockedIncrement64(&g_gp_h2d_batch);
                    gcl_prof_inc(GCL_PROF_H2D_UM_COPIES);
                    if (qpc_prof_on()) InterlockedIncrement64(&g_qp_h2d_p_batch);
                    size_t n16 = (size_t)pout_r.n16;
                    CUresult qr = gcl_queue_d2d_batch_st(b->dev, snap_va, (uint64_t)d, n16, st);
                    if (qr == CUDA_SUCCESS) {
                        qr = flush_dev_batch(b->dev);
                        if (qr == CUDA_SUCCESS && used_bank < 2U && dc->pending_tag != 0U) {
                            dc->h2d_ring_gr_tag[used_bank] = dc->pending_tag;
                        }
                        if (qr == CUDA_SUCCESS && pout_r.tail_w32_cnt > 0U) {
                            uint32_t nw32 = pout_r.tail_w32_cnt;
                            for (uint32_t k = 0; k < nw32; k++) {
                                uint32_t v = 0;
                                memcpy(&v, (const uint8_t *)s + n16 + k * 4U, 4);
                                dc->w32_va[dc->w32_cnt] = (uint64_t)d + n16 + k * 4ULL;
                                dc->w32_val[dc->w32_cnt] = v;
                                dc->w32_cnt++;
                            }
                        }
                    }
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                    return qr;
                }
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
            }
        }
    }
    return cuMemcpyHtoD_v2(d, s, n);
}
static CUresult cuMemcpyDtoHAsync_v2_impl(void *d, CUdeviceptr s, size_t n, CUstream st);
DLLEXPORT CUresult cuMemcpyDtoHAsync_v2(void *d, CUdeviceptr s, size_t n, CUstream st) {
    if (!qpc_prof_on()) return cuMemcpyDtoHAsync_v2_impl(d, s, n, st);
    LONG64 t0 = qp_now();
    CUresult r = cuMemcpyDtoHAsync_v2_impl(d, s, n, st);
    InterlockedIncrement64(&g_qp_d2ha_cnt);
    InterlockedAdd64(&g_qp_d2ha_bytes, (LONG64)n);
    InterlockedAdd64(&g_qp_d2ha_ticks, qp_now() - t0);
    return r;
}
static CUresult cuMemcpyDtoHAsync_v2_impl(void *d, CUdeviceptr s, size_t n, CUstream st) {
    if (gcl_is_capturing(st)) { gcl_capture_push_aux(2, 0, (uint64_t)(uintptr_t)d, (uint64_t)s, n, g_cur_dev, st); return CUDA_SUCCESS; }
    if (n) {
        void *real_d = d;
        (void)find_uva_any(d, n, g_cur_dev, &real_d);
        if (real_d != d) d = real_d;
    }
    if (n >= 16 && (n / 16ULL) <= 0xFFFFFFFFULL) {
        uint64_t off = 0;
        gcl_drv_buf *b = find_buf_cur_first(s, &off);
        if (b) {
            ensure_um_doorbell(b->dev);
            gcl_drv_dev *dc = &g_devs[b->dev];
            int ce2_um_live = (dc->um_ready && ((((volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100))[19] & 1U) != 0U));
            int ce2_kmd_live = (!dc->um_ready && dc->is_wddm && dc->ce2_ready);
            int ce2_live = (ce2_um_live || ce2_kmd_live);
            int um_gr_ok = (!(gcl_env_flags() & GCL_ENV_NO_UM_GPFIFO) && dc->um_ready && dc->um.push_va != 0ULL &&
                            !dc->sticky_err && gcl_cuda_rs_copy_sass_supported(dc->boot0));
            int aligned16 = ((((uintptr_t)d | (uint64_t)s | n) & 15) == 0);
            uint64_t uva = (aligned16 || ce2_live) ? find_uva_any(d, n, b->dev, NULL) : 0ULL;
            gcl_rs_d2ha_plan_in din = { (uint64_t)(uintptr_t)d, (uint64_t)s, (uint64_t)n, uva != 0ULL ? 1U : 0U, ce2_live ? 1U : 0U };
            gcl_rs_d2ha_plan_out dout = {0};
            gcl_cuda_rs_xfer_plan_d2h_async(&din, &dout);
            if (um_gr_ok && dout.route == GCL_RS_D2HA_ROUTE_CE2_UVA && !aligned16 &&
                n <= GCL_D2H_STG_BYTES && (b->va & 15ULL) == 0ULL) {
                /* Unaligned <= 2 MiB D2H: fall through to zero-IOCTL UM_STG in cuMemcpyDtoH_v2. */
                return cuMemcpyDtoH_v2(d, s, n);
            }
            if (dout.route == GCL_RS_D2HA_ROUTE_CE2_UVA ||
                (dout.route == GCL_RS_D2HA_ROUTE_BATCH_D2D && !um_gr_ok && ce2_live)) {
                /* Route large > 2 MiB (or non-UM / non-16B-aligned with CE2) pinned UVA D2H through Hardware Copy Engine (NVC7B5) */
                int use_dev_cs = dc->dev_cs_init;
                if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
                CUresult prior = ce2_live ? flush_dev_batch(b->dev) : gcl_wait_owner(b->dev);
                if (prior != CUDA_SUCCESS) {
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                    return prior;
                }
                GCL6_VRAM_XFER xf = { GCL6_MAGIC, b->id, 8U, off, n, uva, 0 };
                DWORD ret = 0;
                if (gcl_ioctl(dc->h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL) && xf.rep == n) {
                    gcl_note_host_write(dc, d, n);
                    dc->hw_pending = 1;
                    int using_ce2 = ce2_live;
                    dc->pending_tag = using_ce2 ? 0U : (uint32_t)xf.offset;
                    gcl_prof_inc(GCL_PROF_D2H_KMD_COPIES);
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                    return CUDA_SUCCESS;
                }
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
            }
            if (um_gr_ok && (dout.route == GCL_RS_D2HA_ROUTE_BATCH_D2D ||
                (dout.route == GCL_RS_D2HA_ROUTE_CE2_UVA && dout.can_fallback_batch))) {
                CRITICAL_SECTION *cs = dc->dev_cs_init ? &dc->dev_cs : (g_cs_init ? &g_um_cs : NULL);
                if (cs) EnterCriticalSection(cs);
                CUresult qr = flush_dev_batch(b->dev);
                if (qr == CUDA_SUCCESS) qr = gcl_queue_d2d_batch_st(b->dev, (uint64_t)s, uva, n, st);
                if (qr == CUDA_SUCCESS) {
                    gcl_note_host_write(dc, d, n);
                    gcl_prof_inc(GCL_PROF_D2H_UM_COPIES);
                }
                if (cs) LeaveCriticalSection(cs);
                return qr;
            }
        }
    }
    return cuMemcpyDtoH_v2(d, s, n);
}
/* Resolve a GPU VA on access_dev that maps directly to [owner_buf->vram_pa + owner_off, +len)
 * on owner_dev via BAR1 P2P. When allow_slide != 0 and peer VA mappings are not locked,
 * slides owner_dev's 256 MiB BAR1 window if needed (syncing access_dev first so no in-flight
 * BAR1 copy references the old window). */
static uint64_t gcl_resolve_peer_bar1_va(int access_dev, int owner_dev, gcl_drv_buf *owner_buf,
                                         uint64_t owner_off, uint64_t owner_va, size_t len, int allow_slide) {
    if (!owner_buf || access_dev == owner_dev || access_dev < 0 || owner_dev < 0 ||
        access_dev >= g_ndevs || owner_dev >= g_ndevs || !len)
        return 0ULL;
    if (gcl_env_flags() & GCL_ENV_NO_PEER_BAR1) return 0ULL;
    if (owner_buf->peer_mapped_mask & (1ULL << access_dev)) return owner_va;
    gcl_ensure_bar1_win(owner_dev);
    uint64_t bm_base = g_devs[owner_dev].bar1_mapped_base;
    uint64_t bm_len = g_devs[owner_dev].bar1_mapped_bytes;
    uint64_t pa = owner_buf->vram_pa ? (owner_buf->vram_pa + owner_off) : 0ULL;
    if (!g_devs[owner_dev].bar1_pa || bm_len < (4ULL << 20) || !pa || len > bm_len) return 0ULL;
    int in_win = (pa >= bm_base && (pa - bm_base) + len <= bm_len);
    if (!in_win && allow_slide) {
        int peer_va_locked = (InterlockedCompareExchange(&g_devs[owner_dev].peer_imported_count, 0, 0) > 0);
        if (!peer_va_locked) {
            AcquireSRWLockExclusive(&gcl_peer_transfer);
            peer_va_locked = (InterlockedCompareExchange(&g_devs[owner_dev].peer_imported_count, 0, 0) > 0);
            bm_base = g_devs[owner_dev].bar1_mapped_base;
            bm_len = g_devs[owner_dev].bar1_mapped_bytes;
            in_win = (pa >= bm_base && (pa - bm_base) + len <= bm_len);
            if (!in_win && !peer_va_locked) {
                /* Drain access_dev and owner_dev before sliding owner_dev's BAR1 aperture. */
                for (int dd = 0; dd < g_ndevs; dd++) {
                    if (dd != access_dev && dd != owner_dev && g_ndevs <= 2) continue;
                    gcl_drv_dev *ddc = &g_devs[dd];
                    CRITICAL_SECTION *dcs = ddc->dev_cs_init ? &ddc->dev_cs : NULL;
                    if (dcs) EnterCriticalSection(dcs);
                    (void)flush_dev_batch(dd);
                    if (ddc->hw_pending) (void)sync_dev_hw(dd);
                    if (dcs) LeaveCriticalSection(dcs);
                }
                uint64_t shdr[8] = { GCL6_MAGIC, GCL6_OP_HW_INFO, 2ULL, pa, (uint64_t)len, 0, 0, 0 }, srep[8] = { 0 };
                GCL6_REQ_PKT spkt = { (uint64_t)(uintptr_t)shdr, 64, 0, (uint64_t)(uintptr_t)srep, 64, 0, 0, 0, 0 };
                DWORD sret = 0;
                if (gcl_ioctl(g_devs[owner_dev].h, IOCTL_GCL6_REQ, &spkt, sizeof(spkt), &spkt, sizeof(spkt), &sret, NULL) && srep[5] == 1ULL) {
                    g_devs[owner_dev].bar1_mapped_base = srep[2];
                    bm_base = srep[2];
                    bm_len = srep[3];
                    in_win = (pa >= bm_base && (pa - bm_base) + len <= bm_len);
                    NLOG("[nvcuda] dev%d async BAR1 slide -> 0x%llx (%llu MiB)\n",
                         owner_dev, (unsigned long long)srep[2], (unsigned long long)(srep[3] >> 20));
                }
            }
            ReleaseSRWLockExclusive(&gcl_peer_transfer);
        }
    }
    if (!in_win) return 0ULL;
    gcl_drv_dev *ad = &g_devs[access_dev];
    if (!ad->peer_bar1_va[owner_dev]) {
        uint64_t pva = 0ULL, pbid = 0ULL;
        if (drv_req(ad->h, GCL6_OP_MAP_PEER_BAR1, g_devs[owner_dev].bar1_pa, bm_len, NULL, 0, &pva, &pbid) == 0 && pva) {
            ad->peer_bar1_va[owner_dev] = pva;
            ad->peer_bar1_bid[owner_dev] = (uint32_t)pbid;
            if (allow_slide) (void)drv_req(ad->h, GCL6_OP_SYNC, 0, 0, NULL, 0, NULL, NULL);
        }
    }
    if (!ad->peer_bar1_va[owner_dev]) return 0ULL;
    return ad->peer_bar1_va[owner_dev] + (pa - bm_base);
}

static int gcl_stream_dev(CUstream st);

/* Async GPU-only BAR1 peer copy for 16B-aligned n >= 16 transfers (zero CPU stall). */
static int gcl_try_peer_copy_async(CUdeviceptr dst, int dstDev, CUdeviceptr src, int srcDev,
                                   size_t n, CUstream st, CUresult *out_rc) {
    if (n < 16 || (((uint64_t)dst | (uint64_t)src | n) & 15) != 0 || (n / 16ULL) > 0xFFFFFFFFULL)
        return 0;
    uint64_t os = 0, od = 0;
    gcl_drv_buf *bs = (srcDev >= 0) ? find_buf_dev(src, srcDev, &os) : find_buf_cur_first(src, &os);
    gcl_drv_buf *bd = (dstDev >= 0) ? find_buf_dev(dst, dstDev, &od) : find_buf_cur_first(dst, &od);
    if (!bs || !bd || bs->dev == bd->dev || os > bs->len || od > bd->len ||
        n > bs->len - os || n > bd->len - od)
        return 0;
    int stream_dev = gcl_stream_dev(st);
    if (stream_dev == bs->dev) {
        /* Case A: push-copy from src GPU to dst GPU BAR1 */
        uint64_t peer_dst_va = gcl_resolve_peer_bar1_va(bs->dev, bd->dev, bd, od, (uint64_t)dst, n, 1);
        if (peer_dst_va) {
            int hold_shared = (InterlockedCompareExchange(&g_devs[bd->dev].peer_imported_count, 0, 0) == 0);
            CUresult r = CUDA_ERROR_UNKNOWN;
            if (hold_shared) {
                AcquireSRWLockShared(&gcl_peer_transfer);
                peer_dst_va = gcl_resolve_peer_bar1_va(bs->dev, bd->dev, bd, od, (uint64_t)dst, n, 0);
            }
            if (peer_dst_va) r = gcl_queue_d2d_batch_st(bs->dev, (uint64_t)src, peer_dst_va, n, st);
            if (hold_shared) ReleaseSRWLockShared(&gcl_peer_transfer);
            if (r == CUDA_SUCCESS) {
                g_devs[bd->dev].um_dirty = 1;
                if (g_devs[bd->dev].um_ready && g_devs[bd->dev].um.sem_va) {
                    volatile uint32_t *dust = (volatile uint32_t *)(uintptr_t)(g_devs[bd->dev].um.sem_va + 0x100);
                    InterlockedOr((volatile LONG *)&dust[4], 2);
                }
                gcl_peer_stat(0, bs->dev, bd->dev, n);
                gcl_prof_inc(GCL_PROF_P2P_UM_GR_COPIES);
            }
            if (peer_dst_va) {
                if (out_rc) *out_rc = r;
                return 1;
            }
        }
    } else if (stream_dev == bd->dev) {
        /* Case B: destination stream (`stream_dev == bd->dev`).
         * Use two-way `peer_sem` acquire/release + CE2 posted-write push from `bs->dev`
         * into `bd->dev`'s BAR1 (`peer_dst_va`) to avoid uncached PCIe reads and GR deadlock. */
        uint64_t peer_dst_va = gcl_resolve_peer_bar1_va(bs->dev, bd->dev, bd, od, (uint64_t)dst, n, 1);
        if (peer_dst_va && !(gcl_env_flags() & GCL_ENV_NO_PEER_CE2_PUSH)) {
            ensure_um_doorbell(bs->dev);
            ensure_um_doorbell(bd->dev);
            gcl_drv_dev *sdc = &g_devs[bs->dev];
            gcl_drv_dev *ddc = &g_devs[bd->dev];
            int um_gr_push_init = gcl_cuda_rs_xfer_plan_peer_case_b_um_gr(
                (uint64_t)src, peer_dst_va, (uint64_t)n,
                gcl_cuda_rs_copy_sass_supported(sdc->boot0),
                sdc->um_ready ? 1 : 0, sdc->um.push_va != 0ULL ? 1 : 0,
                (gcl_env_flags() & GCL_ENV_NO_UM_GPFIFO) ? 1 : 0);
            if (sdc->um_ready && ddc->um_ready && (um_gr_push_init || sdc->um.ce_ready)) {
                (void)gcl_ensure_um_ext_ring(bs->dev);
                (void)gcl_ensure_um_ext_ring(bd->dev);
                (void)gcl_ensure_peer_sem(bs->dev);
                (void)gcl_ensure_peer_sem(bd->dev);
                if (sdc->um_ext_cpu && ddc->um_ext_cpu &&
                    g_peer_sem_va[bs->dev] && g_peer_sem_va[bd->dev]) {
                    int ok = 1;
                    uint32_t seq1 = 0U, seq2 = 0U;
                    {
                        CRITICAL_SECTION *dcs = ddc->dev_cs_init ? &ddc->dev_cs : (g_cs_init ? &g_um_cs : NULL);
                        if (dcs) EnterCriticalSection(dcs);
                        if (flush_dev_batch(bd->dev) != CUDA_SUCCESS) ok = 0;
                        if (ok && ddc->hw_pending) {
                            seq1 = ++ddc->peer_ev_seq;
                            if (seq1 == 0U) {
                                (void)sync_dev_hw(bd->dev);
                                if (g_peer_sem_cpu) g_peer_sem_cpu[bd->dev * 16] = 0U;
                                seq1 = ++ddc->peer_ev_seq;
                            }
                            if (ddc->hw_pending) {
                                uint64_t pva_d = g_peer_sem_va[bd->dev] + (uint64_t)bd->dev * 64ULL;
                                if (!gcl_um_emit_peer_sem_locked(bd->dev, pva_d, seq1, 0x00100001U, 0)) ok = 0;
                            } else {
                                seq1 = 0U;
                            }
                        }
                        if (dcs) LeaveCriticalSection(dcs);
                    }
                    if (ok) {
                        CRITICAL_SECTION *scs = sdc->dev_cs_init ? &sdc->dev_cs : (g_cs_init ? &g_um_cs : NULL);
                        int hold_shared = (InterlockedCompareExchange(&ddc->peer_imported_count, 0, 0) == 0);
                        if (hold_shared) {
                            AcquireSRWLockShared(&gcl_peer_transfer);
                            peer_dst_va = gcl_resolve_peer_bar1_va(bs->dev, bd->dev, bd, od, (uint64_t)dst, n, 0);
                            if (!peer_dst_va) ok = 0;
                        }
                        if (ok) {
                            if (scs) EnterCriticalSection(scs);
                            if (flush_dev_batch(bs->dev) != CUDA_SUCCESS) ok = 0;
                            if (ok && seq1 != 0U) {
                                uint64_t pva_s_wait = g_peer_sem_va[bs->dev] + (uint64_t)bd->dev * 64ULL;
                                if (!gcl_um_emit_peer_sem_locked(bs->dev, pva_s_wait, seq1, 0x00001003U, 0)) ok = 0;
                            }
                            if (ok) {
                                int use_gr = gcl_cuda_rs_xfer_plan_peer_case_b_um_gr(
                                    (uint64_t)src, peer_dst_va, (uint64_t)n,
                                    gcl_cuda_rs_copy_sass_supported(sdc->boot0),
                                    sdc->um_ready ? 1 : 0, sdc->um.push_va != 0ULL ? 1 : 0,
                                    (gcl_env_flags() & GCL_ENV_NO_UM_GPFIFO) ? 1 : 0);
                                if (use_gr) {
                                    if (gcl_queue_d2d_batch_st(bs->dev, (uint64_t)src, peer_dst_va, n, NULL) != CUDA_SUCCESS ||
                                        flush_dev_batch(bs->dev) != CUDA_SUCCESS) {
                                        ok = 0;
                                    } else {
                                        gcl_prof_inc(GCL_PROF_P2P_UM_GR_COPIES);
                                    }
                                } else {
                                    GCL6_VRAM_XFER xf = { GCL6_MAGIC, bs->id, 8U, os, (uint64_t)n, peer_dst_va, 0ULL };
                                    DWORD ret = 0;
                                    if (!gcl_ioctl(sdc->h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL) || xf.rep != (uint64_t)n) {
                                        ok = 0;
                                    } else {
                                        sdc->hw_pending = 1;
                                        sdc->um_dirty = 1;
                                        gcl_prof_inc(GCL_PROF_P2P_KMD_COPIES);
                                    }
                                }
                            }
                            if (ok) {
                                seq2 = ++sdc->peer_ev_seq;
                                if (seq2 == 0U) {
                                    (void)sync_dev_hw(bs->dev);
                                    if (g_peer_sem_cpu) g_peer_sem_cpu[bs->dev * 16] = 0U;
                                    seq2 = ++sdc->peer_ev_seq;
                                }
                                {
                                    uint64_t pva_s_rel = g_peer_sem_va[bs->dev] + (uint64_t)bs->dev * 64ULL;
                                    if (!gcl_um_emit_peer_sem_locked(bs->dev, pva_s_rel, seq2, 0x00100001U, 0)) ok = 0;
                                }
                            }
                            if (scs) LeaveCriticalSection(scs);
                        }
                        if (hold_shared) ReleaseSRWLockShared(&gcl_peer_transfer);
                    }
                    if (ok && seq2 != 0U) {
                        CRITICAL_SECTION *dcs = ddc->dev_cs_init ? &ddc->dev_cs : (g_cs_init ? &g_um_cs : NULL);
                        if (dcs) EnterCriticalSection(dcs);
                        {
                            uint64_t pva_d_wait = g_peer_sem_va[bd->dev] + (uint64_t)bs->dev * 64ULL;
                            if (!gcl_um_emit_peer_sem_locked(bd->dev, pva_d_wait, seq2, 0x00001003U, 1)) ok = 0;
                        }
                        if (ok && ddc->hw_pending && ddc->pending_tag) {
                            gcl_stream_mark_gr(st, ddc->um_epoch, ddc->pending_tag);
                        }
                        if (dcs) LeaveCriticalSection(dcs);
                    }
                    if (ok) {
                        gcl_peer_stat(0, bs->dev, bd->dev, n);
                        if (out_rc) *out_rc = CUDA_SUCCESS;
                        return 1;
                    }
                }
            }
        }
        /* Fallback: pull-copy on dst GPU from src GPU BAR1 */
        {
            uint64_t peer_src_va = gcl_resolve_peer_bar1_va(bd->dev, bs->dev, bs, os, (uint64_t)src, n, 1);
            if (peer_src_va) {
                int hold_shared = (InterlockedCompareExchange(&g_devs[bs->dev].peer_imported_count, 0, 0) == 0);
                CUresult r = CUDA_ERROR_UNKNOWN;
                if (hold_shared) {
                    AcquireSRWLockShared(&gcl_peer_transfer);
                    peer_src_va = gcl_resolve_peer_bar1_va(bd->dev, bs->dev, bs, os, (uint64_t)src, n, 0);
                }
                if (peer_src_va) r = gcl_queue_d2d_batch_st(bd->dev, peer_src_va, (uint64_t)dst, n, st);
                if (hold_shared) ReleaseSRWLockShared(&gcl_peer_transfer);
                if (r == CUDA_SUCCESS) {
                    gcl_peer_stat(0, bs->dev, bd->dev, n);
                }
                if (peer_src_va) {
                    if (out_rc) *out_rc = r;
                    return 1;
                }
            }
        }
    }
    if (getenv("GCL6_PEER_STATS")) {
        static int miss_log = 0;
        if (miss_log < 8) {
            miss_log++;
            fprintf(stderr, "[peer-async-miss] %d->%d st_dev=%d len=%zu src_pa=0x%llx dst_pa=0x%llx dbar1=[0x%llx..+0x%llx] sbar1=[0x%llx..+0x%llx] lock=%llu/%llu\n",
                    bs->dev, bd->dev, stream_dev, n,
                    (unsigned long long)(bs->vram_pa + os), (unsigned long long)(bd->vram_pa + od),
                    (unsigned long long)g_devs[bd->dev].bar1_mapped_base, (unsigned long long)g_devs[bd->dev].bar1_mapped_bytes,
                    (unsigned long long)g_devs[bs->dev].bar1_mapped_base, (unsigned long long)g_devs[bs->dev].bar1_mapped_bytes,
                    (unsigned long long)g_devs[bs->dev].peer_enabled_mask, (unsigned long long)g_devs[bd->dev].peer_enabled_mask);
            fflush(stderr);
        }
    }
    return 0;
}

DLLEXPORT CUresult cuMemcpyDtoDAsync_v2(CUdeviceptr d, CUdeviceptr s, size_t n, CUstream st) {
    watch_va_init();
    if (g_watch_va && ((d <= g_watch_va + 0x100 && d + n > g_watch_va - 0x100) ||
                       (s <= g_watch_va + 0x100 && s + n > g_watch_va - 0x100))) {
        fprintf(stderr, "[WVA D2DA] cap=%d dst=%llx src=%llx n=%zu\n", g_capturing, (unsigned long long)d, (unsigned long long)s, n);
        fflush(stderr);
    }
    if (gcl_is_capturing(st)) {
        uint64_t off;
        gcl_drv_buf *sb = find_buf_cur_first(s, &off), *db = find_buf_cur_first(d, &off);
        if (sb && db && sb->dev != db->dev) return gcl_capture_peer(d, db->dev, s, sb->dev, n, st);
        gcl_capture_push_aux(1, 0, d, s, n, g_cur_dev, st);
        return CUDA_SUCCESS;
    }
    if (n >= 16 && (((uint64_t)d | (uint64_t)s | n) & 15) == 0 && (n / 16ULL) <= 0xFFFFFFFFULL) {
        uint64_t doff = 0, soff = 0;
        gcl_drv_buf *db = find_buf_cur_first(d, &doff);
        gcl_drv_buf *sb = find_buf_cur_first(s, &soff);
        if (db && sb && db->dev == sb->dev && gcl_cuda_rs_copy_sass_supported(g_devs[db->dev].boot0)) {
            return gcl_queue_d2d_batch_st(db->dev, (uint64_t)s, (uint64_t)d, n, st);
        }
        if (db && sb && db->dev != sb->dev) {
            CUresult prc = CUDA_SUCCESS;
            if (gcl_try_peer_copy_async(d, db->dev, s, sb->dev, n, st, &prc)) return prc;
        }
    }
    return cuMemcpyDtoD_v2(d, s, n);
}
DLLEXPORT CUresult cuMemcpyPeer(CUdeviceptr d, CUcontext dc, CUdeviceptr s, CUcontext sc, size_t n) {
    int dst = gcl_context_ordinal(dc), src = gcl_context_ordinal(sc);
    if (dst < 0 || src < 0) return CUDA_ERROR_INVALID_CONTEXT;
    return gcl_memcpy_peer_devs(d, dst, s, src, n);
}
DLLEXPORT CUresult cuMemcpyPeerAsync(CUdeviceptr d, CUcontext dc, CUdeviceptr s, CUcontext sc, size_t n, CUstream st) {
    int dst = gcl_context_ordinal(dc), src = gcl_context_ordinal(sc);
    if (dst < 0 || src < 0) return CUDA_ERROR_INVALID_CONTEXT;
    if (gcl_is_capturing(st)) return gcl_capture_peer(d, dst, s, src, n, st);
    if (dst != src) {
        CUresult prc = CUDA_SUCCESS;
        if (gcl_try_peer_copy_async(d, dst, s, src, n, st, &prc)) return prc;
    }
    return gcl_memcpy_peer_devs(d, dst, s, src, n);
}
/* Memset is implemented as an H2D seed and doubling D2D copies.
 * A nonblocking stream can still depend on earlier work in that stream.
 * The synchronous seed has no stream argument, so drain the owning device
 * before it can enter the independent CE2 path. */
static int gcl_fill_is_concurrent(gcl_drv_dev *dc, CUstream st) {
    int diff_stream = (dc->last_gr_stream != 0ULL &&
        ((st == NULL && dc->gr_all_nonblocking) ||
         (st != NULL && gcl_stream_is_nb_raw(st) && (uint64_t)(uintptr_t)st != dc->last_gr_stream)));
    return (diff_stream &&
        (!dc->gr_multi_stream || dc->gr_all_nonblocking || gcl_independent_graph(dc, st)));
}
/* Queue a 16-byte-aligned fill on GR0 in strict stream order without stalling the CPU. */
static CUresult gcl_memset_gr_async(CUdeviceptr dstDevice, uint32_t pat32, size_t bytes, CUstream st) {
    uint64_t off = 0;
    gcl_drv_buf *b = find_buf_cur_first(dstDevice, &off);
    if (!b)
        return CUDA_ERROR_INVALID_VALUE;
    gcl_rs_memset_gr_async_plan mplan;
    if (!gcl_cuda_rs_plan_memset_gr_async((uint64_t)dstDevice, off, b->len, bytes, &mplan))
        return CUDA_ERROR_INVALID_VALUE;
    if (!mplan.is_fully_aligned || mplan.core_bytes == 0U || mplan.gx == 0U)
        return CUDA_ERROR_NOT_READY;
    gcl_drv_dev *dc = &g_devs[b->dev];
    /* Ensure h2d_ring (and permanent 64 KiB read-only zero slice) BEFORE taking dev_cs
     * to respect the global lock order: g_cs -> dev_cs. */
    gcl_h2d_ring_ensure(b->dev);
    int use_dev_cs = dc->dev_cs_init;
    if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
    if (!dc->h2d_ring_va) {
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return CUDA_ERROR_NOT_READY;
    }
    CUresult qr = CUDA_SUCCESS;
    if (dc->d2d_q_cnt) qr = flush_dev_d2d_q(b->dev);
    if (qr == CUDA_SUCCESS && dc->w32_cnt) qr = flush_dev_w32_why(b->dev, 3);
    if (qr != CUDA_SUCCESS) {
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return qr;
    }
    gcl_rs_memset_step steps[64];
    uint32_t nsteps = gcl_cuda_rs_plan_memset_doubling(bytes, (pat32 == 0U) ? 1 : 0, GCL_H2D_ZERO_BYTES, 4096U, steps, 64U);
    if (!nsteps) {
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return CUDA_ERROR_NOT_READY;
    }
    if (pat32 == 0U) {
        uint64_t zero_va = dc->h2d_ring_va + 2ULL * GCL_H2D_RING_BANK;
        if (bytes <= 262144U) {
            /* Fast path A: zero-fill directly from permanent read-only zero slice.
             * No memcpy, no ring wrap, no DataDirty flush, no forced doorbell. */
            for (uint32_t i = 0; qr == CUDA_SUCCESS && i < nsteps; i++) {
                qr = gcl_queue_d2d_batch(b->dev, zero_va, (uint64_t)dstDevice + steps[i].dst_off, (size_t)steps[i].len);
            }
            if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
            return qr;
        }
        /* Fast path B: large zero-fill (>256 KiB). Flush prior batch, set DataDirty once,
         * seed 64 KiB from permanent zero slice, double in VRAM, then flush. */
        if (dc->nbatch) qr = flush_dev_batch(b->dev);
        if (qr != CUDA_SUCCESS) {
            if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
            return qr;
        }
        if (dc->um_ready) {
            volatile uint32_t *ust = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
            InterlockedOr((volatile LONG *)&ust[4], 2);
        }
        InterlockedIncrement64(&g_gp_h2d_batch);
        for (uint32_t i = 0; qr == CUDA_SUCCESS && i < nsteps; i++) {
            uint64_t src_va = (steps[i].src_kind == 0U) ? zero_va : (uint64_t)dstDevice;
            qr = gcl_queue_d2d_batch_st(b->dev, src_va, (uint64_t)dstDevice + steps[i].dst_off, (size_t)steps[i].len, st);
        }
        if (qr == CUDA_SUCCESS && dc->nbatch) qr = flush_dev_batch(b->dev);
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return qr;
    }
    /* Non-zero fill path */
    size_t seed = (size_t)steps[0].len;
    uint32_t tmp[1024];
    size_t nwords = seed / 4U;
    for (size_t i = 0; i < nwords; i++) tmp[i] = pat32;
    if (dc->nbatch) qr = flush_dev_batch(b->dev);
    if (qr != CUDA_SUCCESS) {
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return qr;
    }
    uint32_t used_bank = 0xFFFFFFFFU;
    uint64_t snap_va = gcl_h2d_ring_snapshot_bank(b->dev, tmp, seed, &used_bank);
    if (!snap_va) {
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return CUDA_ERROR_NOT_READY;
    }
    if (dc->um_ready) {
        volatile uint32_t *ust = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
        InterlockedOr((volatile LONG *)&ust[4], 2);
    }
    InterlockedIncrement64(&g_gp_h2d_batch);
    for (uint32_t i = 0; qr == CUDA_SUCCESS && i < nsteps; i++) {
        uint64_t src_va = (steps[i].src_kind == 0U) ? snap_va : (uint64_t)dstDevice;
        qr = gcl_queue_d2d_batch_st(b->dev, src_va, (uint64_t)dstDevice + steps[i].dst_off, (size_t)steps[i].len, st);
    }
    if (qr == CUDA_SUCCESS && dc->nbatch) qr = flush_dev_batch(b->dev);
    if (qr == CUDA_SUCCESS && used_bank < 2U && dc->pending_tag != 0U) {
        dc->h2d_ring_gr_tag[used_bank] = dc->pending_tag;
    }
    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
    return qr;
}
static CUresult gcl_prepare_fill_st(CUdeviceptr dst, size_t count, size_t width, CUstream st, int is_async) {
    uint64_t off = 0;
    gcl_drv_buf *b = find_buf_cur_first(dst, &off);
    if (!b || off >= b->len || count > (b->len - off) / width)
        return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_dev *dc = &g_devs[b->dev];
    CUresult rc = flush_dev_batch(b->dev);
    int allow_concurrent = (is_async && gcl_fill_is_concurrent(dc, st));
    if (rc == CUDA_SUCCESS && dc->hw_pending && !allow_concurrent) {
        snprintf(g_sync_why_buf, sizeof(g_sync_why_buf), "fill_st(a=%d,st=%p,lst=%llx,nb=%d,w=%zu,N=%zu)",
                 is_async, (void *)st, (unsigned long long)dc->last_gr_stream, dc->gr_all_nonblocking, width, count);
        g_sync_why = g_sync_why_buf;
        return sync_dev_hw(b->dev);
    }
    return rc;
}
static CUresult cuMemsetD8_impl(CUdeviceptr dstDevice, unsigned char uc, size_t N, CUstream st, int is_async) {
    if (!N) return CUDA_SUCCESS;
    if (is_async && N >= 16 && (((uint64_t)dstDevice | N) & 15) == 0 && (N / 16ULL) <= 0xFFFFFFFFULL) {
        uint64_t off = 0;
        gcl_drv_buf *b = find_buf_cur_first(dstDevice, &off);
        if (b && !gcl_fill_is_concurrent(&g_devs[b->dev], st)) {
            CUresult ar = gcl_memset_gr_async(dstDevice, (uint32_t)uc * 0x01010101U, N, is_async ? st : NULL);
            if (ar != CUDA_ERROR_NOT_READY) return ar;
        }
    }
    CUresult prep = gcl_prepare_fill_st(dstDevice, N, 1, st, is_async);
    if (prep != CUDA_SUCCESS) return prep;
    size_t seed = (N < 4096) ? (N & ~(size_t)15) : 4096;
    if (!seed) {
        uint8_t *tmp = (uint8_t *)malloc(N);
        if (!tmp) return CUDA_ERROR_OUT_OF_MEMORY;
        memset(tmp, uc, N);
        CUresult r = cuMemcpyHtoD_v2(dstDevice, tmp, N);
        free(tmp);
        return r;
    }
    uint8_t *tmp = (uint8_t *)malloc(seed);
    if (!tmp) return CUDA_ERROR_OUT_OF_MEMORY;
    memset(tmp, uc, seed);
    CUresult r = cuMemcpyHtoD_v2(dstDevice, tmp, seed);
    free(tmp);
    if (r != CUDA_SUCCESS) return r;
    size_t filled = seed;
    while (filled < N) {
        size_t step = ((N - filled) < filled) ? (N - filled) : filled;
        step &= ~(size_t)15;
        if (!step) {
            uint8_t tail[16];
            memset(tail, uc, N - filled);
            r = cuMemcpyHtoD_v2(dstDevice + filled, tail, N - filled);
            if (r != CUDA_SUCCESS) return r;
            break;
        }
        r = cuMemcpyDtoD_v2(dstDevice + filled, dstDevice, step);
        if (r != CUDA_SUCCESS) return r;
        filled += step;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemsetD8_v2(CUdeviceptr dstDevice, unsigned char uc, size_t N) {
    return cuMemsetD8_impl(dstDevice, uc, N, NULL, 0);
}
DLLEXPORT CUresult cuMemsetD8Async(CUdeviceptr d, unsigned char uc, size_t N, CUstream st) {
    if (gcl_is_capturing(st)) { gcl_capture_push_aux(4, uc, (uint64_t)d, 0, N, g_cur_dev, st); return CUDA_SUCCESS; }
    return cuMemsetD8_impl(d, uc, N, st, 1);
}
/* User-mode VirtualAlloc / WDDM host-pinned allocation & lazy VRAM shadow table.
 * On WDDM (gcl_wddm.sys), GCL6_OP_ALLOC_PINNED returns 0 user VA and GCL6_OP_PIN_UVA is
 * unsupported, so host pinned buffers use 64 KiB-aligned VirtualAlloc memory transferred
 * seamlessly via IOCTL_GCL6_VRAM_XFER, with lazy per-device VRAM shadow backing when
 * cuMemHostGetDevicePointer_v2 is queried. */
#define GCL_MAX_HOST_PINS 1024
typedef struct {
    void        *host;
    size_t       req_len;
    size_t       alloc_len;
    CUdeviceptr  shadow_dptr[GCL_MAX_DEVS];
    int          owner_dev;
    unsigned int flags;
    int          is_valloc; /* 1 = VirtualAlloc'd by cuMemAllocHost/cuMemHostAlloc, 0 = caller buffer */
    int          used;
} gcl_host_pin_entry;
static gcl_host_pin_entry g_host_pins[GCL_MAX_HOST_PINS];

static int gcl_host_pin_record_locked(void *host, size_t req_len, size_t alloc_len,
                                      int owner_dev, unsigned int flags, int is_valloc) {
    for (int i = 0; i < GCL_MAX_HOST_PINS; i++) {
        if (g_host_pins[i].used && g_host_pins[i].host == host) {
            if (req_len > g_host_pins[i].req_len) g_host_pins[i].req_len = req_len;
            if (alloc_len > g_host_pins[i].alloc_len) g_host_pins[i].alloc_len = alloc_len;
            g_host_pins[i].flags |= flags;
            if (is_valloc) g_host_pins[i].is_valloc = 1;
            return i;
        }
    }
    for (int i = 0; i < GCL_MAX_HOST_PINS; i++) {
        if (!g_host_pins[i].used) {
            memset(&g_host_pins[i], 0, sizeof(g_host_pins[i]));
            g_host_pins[i].host = host;
            g_host_pins[i].req_len = req_len;
            g_host_pins[i].alloc_len = alloc_len;
            g_host_pins[i].owner_dev = owner_dev;
            g_host_pins[i].flags = flags;
            g_host_pins[i].is_valloc = is_valloc;
            g_host_pins[i].used = 1;
            return i;
        }
    }
    return -1;
}

static void gcl_host_pin_free_shadows(const CUdeviceptr shadows[GCL_MAX_DEVS]) {
    int saved_dev = g_cur_dev;
    for (int d = 0; d < g_ndevs && d < GCL_MAX_DEVS; d++) {
        if (shadows[d] != 0ULL) {
            g_cur_dev = d;
            (void)cuMemFree_v2(shadows[d]);
        }
    }
    g_cur_dev = saved_dev;
}

DLLEXPORT CUresult cuMemHostRegister_v2(void *p, size_t bytesize, unsigned int flags);
DLLEXPORT CUresult cuMemAllocHost_v2(void **pp, size_t bytesize) {
    if (!pp) return CUDA_ERROR_INVALID_VALUE;
    if (bytesize > SIZE_MAX - 65535U) return CUDA_ERROR_INVALID_VALUE;
    ensure_cs();
    size_t alloc_sz = bytesize ? ((bytesize + 4095U) & ~(size_t)4095U) : 4096U;
    void *ptr = NULL;
    int cur = (g_cur_dev >= 0 && g_cur_dev < g_ndevs) ? g_cur_dev : 0;
    int is_wddm = (g_ndevs > 0 && g_devs[cur].is_wddm) ? 1 : 0;
    int is_valloc = 0;
    if (g_ndevs > 0 && !is_wddm) {
        uint64_t k_va = 0ULL;
        if (drv_req(g_devs[cur].h, GCL6_OP_ALLOC_PINNED, alloc_sz, 0ULL, NULL, 0, &k_va, NULL) == 0 && k_va != 0ULL) {
            ptr = (void *)(uintptr_t)k_va;
        }
    }
    if (!ptr) {
        /* 64 KiB-aligned user-mode VirtualAlloc (zeroed by OS, no kernel contiguous pool limit) */
        ptr = VirtualAlloc(NULL, alloc_sz, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        is_valloc = 1;
    }
    *pp = ptr;
    if (!ptr) return CUDA_ERROR_OUT_OF_MEMORY;
    EnterCriticalSection(&g_cs);
    (void)gcl_host_pin_record_locked(ptr, bytesize ? bytesize : 4096U, alloc_sz, cur, 0U, is_valloc);
    LeaveCriticalSection(&g_cs);
    if (bytesize > 0 && alloc_sz <= (512ULL << 20) && g_ndevs > 0) {
        (void)cuMemHostRegister_v2(ptr, alloc_sz, 0);
    }
    if (getenv("GCL6_LOG_UVA")) {
        fprintf(stderr, "[UVA-AH] sz=%zu alloc=%zu wddm=%d -> %p\n", bytesize, alloc_sz, is_wddm, ptr);
        fflush(stderr);
    }
    NLOG("[nvcuda] cuMemAllocHost(%zu) -> %p (wddm=%d)\n", bytesize, ptr, is_wddm);
    if (bytesize >= 1048576) MLOG("[ms] hostalloc %zu MiB -> %p\n", bytesize >> 20, ptr);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemHostUnregister(void *p);
DLLEXPORT CUresult cuMemFreeHost(void *p) {
    if (!p) return CUDA_SUCCESS;
    ensure_cs();
    CUresult rc = cuMemHostUnregister(p);
    if (rc != CUDA_SUCCESS) return rc;
    CUdeviceptr shadows[GCL_MAX_DEVS];
    memset(shadows, 0, sizeof(shadows));
    int found = 0, was_valloc = 0;
    EnterCriticalSection(&g_cs);
    for (int i = 0; i < GCL_MAX_HOST_PINS; i++) {
        if (g_host_pins[i].used && g_host_pins[i].host == p) {
            memcpy(shadows, g_host_pins[i].shadow_dptr, sizeof(shadows));
            was_valloc = g_host_pins[i].is_valloc;
            g_host_pins[i].used = 0;
            found = 1;
            break;
        }
    }
    LeaveCriticalSection(&g_cs);
    if (found) {
        gcl_host_pin_free_shadows(shadows);
        if (was_valloc) {
            VirtualFree(p, 0, MEM_RELEASE);
            return CUDA_SUCCESS;
        }
    }
    _aligned_free(p);
    return CUDA_SUCCESS;
}

static void mod_prewarm_batch(CUmodule hmod, int dev);

/* ===== Module / Function / Launch API ===== */
static int probe_lazy_fatbin(const uint8_t *fb, const uint8_t **out_pay, size_t *out_psz, size_t *out_csz, size_t *out_uncomp, int *out_zstd) {
    if (!fb) return 0;
    uint32_t fmt = gcl_cuda_rs_fatbin_detect(fb, 16U);
    if (fmt == 3U) {
        uint64_t target = 0ULL;
        if (!gcl_cuda_rs_fatbin_wrapper_target(fb, 16U, &target) || !target) return 0;
        fb = (const uint8_t *)(uintptr_t)target;
        fmt = gcl_cuda_rs_fatbin_detect(fb, 16U);
    }
    gcl_rs_fatbin_hdr hdr;
    size_t span_len = (fmt == 2U) ? gcl_cuda_rs_fatbin_span_len(fb, 16U) : 0;
    if (fmt != 2U || !span_len || !gcl_cuda_rs_fatbin_parse_header(fb, span_len, &hdr)) return 0;
    gcl_rs_fatbin_rec rec;
    if (!gcl_cuda_rs_fatbin_probe_lazy(fb, (size_t)hdr.header_size + (size_t)hdr.fat_size, gcl_cur_max_arch(), &rec)) return 0;
    *out_pay = fb + rec.payload_offset;
    *out_psz = (size_t)rec.payload_size;
    *out_csz = (size_t)rec.compressed_size;
    *out_uncomp = (size_t)rec.uncompressed_size;
    *out_zstd = (rec.compression == 2U) ? 1 : 0;
    return 1;
}

/* ==================== Universal PTX -> SASS JIT Compiler ==================== */
typedef struct {
    uint64_t hash;
    int      sm;
    uint8_t *cubin;
    size_t   len;
} gcl_ptx_cache_entry;

static gcl_ptx_cache_entry g_ptx_cache[64];
static int g_ptx_cache_next = 0;
static volatile LONG g_ptx_seq = 0;
static char g_ptxas_path[MAX_PATH] = {0};
static int g_ptxas_checked = 0;

static uint64_t gcl_fnv1a64(const uint8_t *p, size_t n, uint64_t seed) {
    return gcl_cuda_rs_fatbin_fnv1a64(p, n, seed);
}

static const char *gcl_find_ptxas(void) {
    if (g_ptxas_checked) return g_ptxas_path[0] ? g_ptxas_path : NULL;
    g_ptxas_checked = 1;
    const char *env = getenv("GCL6_PTXAS");
    if (env && GetFileAttributesA(env) != INVALID_FILE_ATTRIBUTES) {
        strncpy(g_ptxas_path, env, MAX_PATH - 1);
        return g_ptxas_path;
    }
    if (SearchPathA(NULL, "ptxas.exe", NULL, MAX_PATH, g_ptxas_path, NULL) > 0) {
        return g_ptxas_path;
    }
    const char *cpath = getenv("CUDA_PATH");
    if (cpath && cpath[0]) {
        char cand[MAX_PATH];
        snprintf(cand, sizeof(cand), "%s\\bin\\ptxas.exe", cpath);
        if (GetFileAttributesA(cand) != INVALID_FILE_ATTRIBUTES) {
            strncpy(g_ptxas_path, cand, MAX_PATH - 1);
            return g_ptxas_path;
        }
    }
    WIN32_FIND_DATAA fd;
    const char *base = "C:\\Program Files\\NVIDIA GPU Computing Toolkit\\CUDA";
    char pat[MAX_PATH];
    snprintf(pat, sizeof(pat), "%s\\v*", base);
    HANDLE h = FindFirstFileA(pat, &fd);
    if (h != INVALID_HANDLE_VALUE) {
        double best_ver = -1.0;
        do {
            if ((fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) && fd.cFileName[0] == 'v') {
                double ver = atof(fd.cFileName + 1);
                char cand[MAX_PATH];
                snprintf(cand, sizeof(cand), "%s\\%s\\bin\\ptxas.exe", base, fd.cFileName);
                if (ver > best_ver && GetFileAttributesA(cand) != INVALID_FILE_ATTRIBUTES) {
                    best_ver = ver;
                    strncpy(g_ptxas_path, cand, MAX_PATH - 1);
                }
            }
        } while (FindNextFileA(h, &fd));
        FindClose(h);
    }
    return g_ptxas_path[0] ? g_ptxas_path : NULL;
}

static int gcl_looks_like_ptx(const uint8_t *buf, size_t max_scan) {
    return gcl_cuda_rs_looks_like_ptx(buf, max_scan);
}

static int gcl_get_target_sm(void) {
    int sm = 86;
    ensure_cs();
    int d = g_cur_dev;
    if (d >= 0 && d < g_ndevs) {
        gcl_drv_dev *dc = &g_devs[d];
        if (dc->cc_major >= 7) sm = dc->cc_major * 10 + dc->cc_minor;
    }
    return sm;
}

typedef struct {
    uint32_t kernel_count;
    uint32_t max_regs;
    uint32_t sum_regs;
    uint32_t max_lmem_bytes;
    uint32_t sum_lmem_bytes;
    uint32_t max_frame_bytes;
    uint32_t sum_frame_bytes;
} gcl_rs_cubin_ptx_metrics;

extern int gcl_cuda_rs_ptx_rewrite_entries(
    const uint8_t *src, size_t src_len, uint32_t mode,
    uint8_t *out, size_t out_cap, size_t *out_len, uint32_t *out_rewritten);
extern int gcl_cuda_rs_cubin_ptx_metrics(
    const uint8_t *cubin, size_t cubin_len, gcl_rs_cubin_ptx_metrics *out);
extern int gcl_cuda_rs_ptx_prefer_candidate(
    const gcl_rs_cubin_ptx_metrics *base, const gcl_rs_cubin_ptx_metrics *cand);
typedef struct {
    uint32_t total_kernels;
    uint32_t accepted_count;
    uint32_t rejected_count;
    uint32_t _pad;
    uint64_t accept_mask;
} gcl_rs_per_kernel_guard;

extern int gcl_cuda_rs_ptx_rewrite_entries_masked(
    const uint8_t *src, size_t src_len, uint32_t mode, uint64_t mask,
    uint8_t *out, size_t out_cap, size_t *out_len, uint32_t *out_rewritten);
extern int gcl_cuda_rs_ptx_per_kernel_mask(
    const uint8_t *ptx_src, size_t ptx_len,
    const uint8_t *base_cubin, size_t base_len,
    const uint8_t *cand_cubin, size_t cand_len,
    uint32_t mode, gcl_rs_per_kernel_guard *out);
extern int gcl_cuda_rs_ptx_cache_lookup(uint64_t hash, uint32_t sm, uint32_t opt_mode, uint64_t *out_ptr, size_t *out_len);
extern int gcl_cuda_rs_ptx_cache_insert(uint64_t hash, uint32_t sm, uint32_t opt_mode, uint64_t ptr, size_t len, uint64_t *out_evicted_ptr);
extern int gcl_cuda_rs_ptx_alt_symbol(
    const uint8_t *name, size_t name_len, uint32_t mode,
    uint8_t *out, size_t out_cap, size_t *out_len);

static int gcl_ptx_cutlass_mode(void) {
    const char *e = getenv("GCL6_PTX_CUTLASS_OPT");
    if (!e || !e[0] || strcmp(e, "0") == 0 || _stricmp(e, "off") == 0) return 0;
    if (strcmp(e, "2") == 0 || _stricmp(e, "guard") == 0 || _stricmp(e, "auto") == 0) return 2;
    return 1;
}

static uint8_t *gcl_run_ptxas_once(const char *ptxas, int sm, const char *ptx, size_t ptx_len, size_t *out_len) {
    char tmpdir[MAX_PATH];
    if (!GetTempPathA(MAX_PATH, tmpdir)) strcpy(tmpdir, ".");
    LONG seq = InterlockedIncrement(&g_ptx_seq);
    DWORD pid = GetCurrentProcessId();
    char in_f[MAX_PATH], out_f[MAX_PATH];
    snprintf(in_f, sizeof(in_f), "%sgcl_jit_%lu_%ld.ptx", tmpdir, (unsigned long)pid, (long)seq);
    snprintf(out_f, sizeof(out_f), "%sgcl_jit_%lu_%ld.cubin", tmpdir, (unsigned long)pid, (long)seq);

    FILE *fp = fopen(in_f, "wb");
    if (!fp) return NULL;
    fwrite(ptx, 1, ptx_len, fp);
    fclose(fp);

    char cmd[1024];
    snprintf(cmd, sizeof(cmd), "\"%s\" -arch=sm_%d -O3 -o \"%s\" \"%s\"", ptxas, sm, out_f, in_f);
    STARTUPINFOA si; PROCESS_INFORMATION pi;
    memset(&si, 0, sizeof(si)); si.cb = sizeof(si);
    memset(&pi, 0, sizeof(pi));
    BOOL ok = CreateProcessA(NULL, cmd, NULL, NULL, FALSE, CREATE_NO_WINDOW, NULL, NULL, &si, &pi);
    uint8_t *cubin = NULL;
    size_t clen = 0;
    if (ok) {
        WaitForSingleObject(pi.hProcess, 30000);
        DWORD ec = 1;
        GetExitCodeProcess(pi.hProcess, &ec);
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
        if (ec == 0) {
            FILE *of = fopen(out_f, "rb");
            if (of) {
                fseek(of, 0, SEEK_END);
                long sz = ftell(of);
                fseek(of, 0, SEEK_SET);
                if (sz > 64) {
                    cubin = (uint8_t *)malloc((size_t)sz);
                    if (cubin && fread(cubin, 1, (size_t)sz, of) == (size_t)sz) clen = (size_t)sz;
                    else { free(cubin); cubin = NULL; }
                }
                fclose(of);
            }
        }
    }
    DeleteFileA(in_f);
    DeleteFileA(out_f);
    if (cubin && clen > 0) *out_len = clen;
    return cubin;
}

static uint8_t *gcl_jit_ptx_to_cubin(const char *ptx, size_t ptx_len, size_t *out_len) {
    if (!ptx || ptx_len == 0 || !out_len) return NULL;
    int sm = gcl_get_target_sm();
    int opt_mode = gcl_ptx_cutlass_mode();
    uint64_t h = gcl_fnv1a64((const uint8_t *)ptx, ptx_len, ((uint64_t)sm) ^ ((uint64_t)opt_mode << 32));
    EnterCriticalSection(&g_um_cs);
    {
        uint64_t cptr = 0;
        size_t clen_hit = 0;
        if (gcl_cuda_rs_ptx_cache_lookup(h, (uint32_t)sm, (uint32_t)opt_mode, &cptr, &clen_hit) && cptr && clen_hit) {
            uint8_t *cp = (uint8_t *)malloc(clen_hit);
            if (cp) {
                memcpy(cp, (const void *)(uintptr_t)cptr, clen_hit);
                *out_len = clen_hit;
            }
            LeaveCriticalSection(&g_um_cs);
            gcl_prof_inc(GCL_PROF_PTX_JIT_CACHE_HITS);
            return cp;
        }
    }
    LeaveCriticalSection(&g_um_cs);

    const char *ptxas = gcl_find_ptxas();
    if (!ptxas) return NULL;

    uint8_t *cubin = NULL;
    size_t clen = 0;

    if (opt_mode == 1) {
        size_t cap = ptx_len + (ptx_len / 4) + 4096;
        uint8_t *rew = (uint8_t *)malloc(cap);
        size_t rlen = 0; uint32_t rcnt = 0;
        if (rew && gcl_cuda_rs_ptx_rewrite_entries((const uint8_t *)ptx, ptx_len, 1, rew, cap, &rlen, &rcnt) == 0 && rcnt > 0) {
            cubin = gcl_run_ptxas_once(ptxas, sm, (const char *)rew, rlen, &clen);
            NLOG("[nvcuda] ptx-jit cutlass opt=1 rewritten=%u cubin=%zu\n", rcnt, clen);
        }
        free(rew);
        if (!cubin) cubin = gcl_run_ptxas_once(ptxas, sm, ptx, ptx_len, &clen);
    } else if (opt_mode == 2) {
        cubin = gcl_run_ptxas_once(ptxas, sm, ptx, ptx_len, &clen);
        if (cubin && clen > 0) {
            gcl_rs_cubin_ptx_metrics bm;
            if (gcl_cuda_rs_cubin_ptx_metrics(cubin, clen, &bm) == 0) {
                size_t cap = ptx_len + (ptx_len / 4) + 4096;
                uint8_t *rew = (uint8_t *)malloc(cap);
                size_t rlen = 0; uint32_t rcnt = 0;
                uint32_t try_mode = 1; /* PrefixCutlass first */
                if (rew && gcl_cuda_rs_ptx_rewrite_entries((const uint8_t *)ptx, ptx_len, try_mode, rew, cap, &rlen, &rcnt) == 0 && rcnt == 0) {
                    /* Entries already contain lowercase cutlass; try NeutralizeCutlass if spilling */
                    if (bm.sum_lmem_bytes + bm.sum_frame_bytes > 0) {
                        try_mode = 2;
                        gcl_cuda_rs_ptx_rewrite_entries((const uint8_t *)ptx, ptx_len, try_mode, rew, cap, &rlen, &rcnt);
                    }
                }
                if (rew && rcnt > 0) {
                    size_t cand_len = 0;
                    uint8_t *cand = gcl_run_ptxas_once(ptxas, sm, (const char *)rew, rlen, &cand_len);
                    gcl_rs_cubin_ptx_metrics cm;
                    if (cand && cand_len > 0 && gcl_cuda_rs_cubin_ptx_metrics(cand, cand_len, &cm) == 0) {
                        gcl_rs_per_kernel_guard pk;
                        memset(&pk, 0, sizeof(pk));
                        if (gcl_cuda_rs_ptx_per_kernel_mask((const uint8_t *)ptx, ptx_len, cubin, clen, cand, cand_len, try_mode, &pk) == 0 && pk.total_kernels > 1 && pk.accepted_count > 0 && pk.rejected_count > 0) {
                            /* Mixed multi-kernel module: selectively rewrite ONLY winning kernels! */
                            size_t mlen = 0; uint32_t mcnt = 0;
                            if (gcl_cuda_rs_ptx_rewrite_entries_masked((const uint8_t *)ptx, ptx_len, try_mode, pk.accept_mask, rew, cap, &mlen, &mcnt) == 0 && mcnt > 0) {
                                size_t mix_len = 0;
                                uint8_t *mix = gcl_run_ptxas_once(ptxas, sm, (const char *)rew, mlen, &mix_len);
                                if (mix && mix_len > 0) {
                                    NLOG("[nvcuda] ptx-jit per-kernel guard mode=%u total=%u accepted=%u rejected=%u mask=0x%llx -> MIXED\n",
                                         try_mode, pk.total_kernels, pk.accepted_count, pk.rejected_count, (unsigned long long)pk.accept_mask);
                                    free(cubin); free(cand);
                                    cubin = mix; clen = mix_len;
                                } else {
                                    free(mix); free(cand);
                                }
                            } else {
                                free(cand);
                            }
                        } else {
                            int prefer = (pk.total_kernels > 0)
                                ? (pk.accepted_count > 0 && pk.rejected_count == 0)
                                : gcl_cuda_rs_ptx_prefer_candidate(&bm, &cm);
                            NLOG("[nvcuda] ptx-jit guard mode=%u total=%u accepted=%u rejected=%u base(regs=%u/%u spill=%u) cand(regs=%u/%u spill=%u) -> %s\n",
                                 try_mode, pk.total_kernels, pk.accepted_count, pk.rejected_count,
                                 bm.max_regs, bm.sum_regs, bm.sum_lmem_bytes + bm.sum_frame_bytes,
                                 cm.max_regs, cm.sum_regs, cm.sum_lmem_bytes + cm.sum_frame_bytes,
                                 prefer ? "CANDIDATE" : "BASE");
                            if (prefer) {
                                free(cubin);
                                cubin = cand;
                                clen = cand_len;
                            } else {
                                free(cand);
                            }
                        }
                    } else {
                        free(cand);
                    }
                }
                free(rew);
            }
        }
    } else {
        cubin = gcl_run_ptxas_once(ptxas, sm, ptx, ptx_len, &clen);
    }

    if (cubin && clen > 0) {
        gcl_prof_inc(GCL_PROF_PTX_JIT_COMPILES);
        uint8_t *stored = (uint8_t *)malloc(clen);
        if (stored) {
            memcpy(stored, cubin, clen);
            uint64_t evicted = 0;
            EnterCriticalSection(&g_um_cs);
            gcl_cuda_rs_ptx_cache_insert(h, (uint32_t)sm, (uint32_t)opt_mode, (uint64_t)(uintptr_t)stored, clen, &evicted);
            LeaveCriticalSection(&g_um_cs);
            if (evicted) free((void *)(uintptr_t)evicted);
        }
        *out_len = clen;
    }
    return cubin;
}

DLLEXPORT CUresult cuModuleLoadData(CUmodule *module, const void *image) {
    if (!module || !image) return CUDA_ERROR_INVALID_VALUE;
    NLOG("[nvcuda] cuModuleLoadData(img=%p, magic=0x%08x)\n", image, *(const uint32_t *)image);
    {
        const uint8_t *lpay = NULL; size_t lpsz = 0, lcsz = 0, luncomp = 0; int lzstd = 0;
        if (!getenv("GCL6_NO_LAZY_MOD") && probe_lazy_fatbin((const uint8_t *)image, &lpay, &lpsz, &lcsz, &luncomp, &lzstd)) {
            uint8_t *cp = (uint8_t *)malloc(lpsz);
            uint64_t mod_id = 0ULL;
            if (cp && gcl_cuda_rs_mod_create(&mod_id) == CUDA_SUCCESS && mod_id) {
                memcpy(cp, lpay, lpsz);
                if (gcl_cuda_rs_mod_set_lazy(mod_id, (uint64_t)(uintptr_t)cp, lpsz, lcsz, luncomp, lzstd) == CUDA_SUCCESS) {
                    *module = (CUmodule)(uintptr_t)mod_id;
                    return CUDA_SUCCESS;
                }
                gcl_rs_mod_free_plan fp;
                (void)gcl_cuda_rs_mod_unload(mod_id, &fp);
            }
            if (cp) free(cp);
        }
    }
    size_t clen = 0; int owned = 0;
    const uint8_t *cubin = extract_cubin_from_fatbin((const uint8_t *)image, &clen, &owned);
    if (cubin && !owned) {
        size_t esz = gcl_cuda_rs_elf64_image_extent(cubin, clen ? clen : (256ULL << 20));
        if (esz > 0) {
            uint8_t *cp = (uint8_t *)malloc(esz);
            if (cp) {
                memcpy(cp, cubin, esz);
                cubin = cp;
                clen = esz;
                owned = 1;
            }
        }
    }
    NLOG("[nvcuda] cuModuleLoadData(%p) -> cubin=%p len=%zu\n", image, cubin, clen);
    if (clen >= 65536) MLOG("[ms] modload len=%zu KiB\n", clen >> 10);
    if (!cubin && gcl_looks_like_ptx((const uint8_t *)image, 4096)) {
        size_t plen = strlen((const char *)image);
        uint8_t *jit = gcl_jit_ptx_to_cubin((const char *)image, plen, &clen);
        if (jit && clen > 0) { cubin = jit; owned = 1; }
    }
    if (!cubin) {
        /* Valid fatbin containing only newer archs (e.g. sm_90/sm_100 in cublas64_12.dll) or PTX-only:
         * return an empty module handle so cublasCreate succeeds on sm_86 without aborting. */
        const uint8_t *raw = (const uint8_t *)image;
        uint32_t cfmt = gcl_cuda_rs_fatbin_detect(raw, 16U);
        if (cfmt == 3U) {
            uint64_t tgt = 0ULL;
            raw = (gcl_cuda_rs_fatbin_wrapper_target(raw, 16U, &tgt) && tgt) ? (const uint8_t *)(uintptr_t)tgt : NULL;
            cfmt = raw ? gcl_cuda_rs_fatbin_detect(raw, 16U) : 0U;
        }
        if (cfmt == 2U) {
            uint64_t mod_id = 0ULL;
            CUresult cr = (CUresult)gcl_cuda_rs_mod_create(&mod_id);
            if (cr != CUDA_SUCCESS) return cr;
            *module = (CUmodule)(uintptr_t)mod_id;
            return CUDA_SUCCESS;
        }
        return CUDA_ERROR_INVALID_IMAGE;
    }
    uint64_t mod_id = 0ULL;
    CUresult cr = (CUresult)gcl_cuda_rs_mod_create(&mod_id);
    if (cr != CUDA_SUCCESS) { if (owned) free((void *)cubin); return cr; }
    (void)gcl_cuda_rs_mod_set_cubin(mod_id, (uint64_t)(uintptr_t)cubin, clen, owned);
    CUmodule hmod = (CUmodule)(uintptr_t)mod_id;
    if (g_ndevs > 0 && g_cur_dev >= 0 && g_cur_dev < g_ndevs) {
        mod_prewarm_batch(hmod, g_cur_dev);
    }
    *module = hmod;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuModuleLoadDataEx(CUmodule *m, const void *img, unsigned int numOpt, void *opt, void **optVal) {
    gcl_rs_jit_options jopt;
    CUresult jrc = (CUresult)gcl_cuda_rs_jit_parse_options(numOpt, (const uint32_t *)opt, (const uint64_t *)(const void *)optVal, &jopt);
    if (jrc != CUDA_SUCCESS) return jrc;
    if (jopt.info_log_buf && jopt.info_log_size) ((char *)(uintptr_t)jopt.info_log_buf)[0] = '\0';
    if (jopt.error_log_buf && jopt.error_log_size) ((char *)(uintptr_t)jopt.error_log_buf)[0] = '\0';
    return cuModuleLoadData(m, img);
}
DLLEXPORT CUresult cuModuleLoad(CUmodule *module, const char *fname) {
    if (!module || !fname || !fname[0]) return CUDA_ERROR_INVALID_VALUE;
    FILE *fp = fopen(fname, "rb");
    if (!fp) { NLOG("[nvcuda] cuModuleLoad('%s') -> FILE_NOT_FOUND\n", fname); return CUDA_ERROR_FILE_NOT_FOUND; }
    if (fseek(fp, 0, SEEK_END) != 0) { fclose(fp); return CUDA_ERROR_UNKNOWN; }
    long sz = ftell(fp);
    if (sz <= 0 || fseek(fp, 0, SEEK_SET) != 0) { fclose(fp); return CUDA_ERROR_INVALID_IMAGE; }
    void *buf = malloc((size_t)sz + 1);
    if (!buf) { fclose(fp); return CUDA_ERROR_OUT_OF_MEMORY; }
    size_t nr = fread(buf, 1, (size_t)sz, fp);
    fclose(fp);
    if (nr != (size_t)sz) { free(buf); return CUDA_ERROR_UNKNOWN; }
    ((char *)buf)[sz] = 0;
    CUresult r = cuModuleLoadData(module, buf);
    if (r == CUDA_SUCCESS && *module) {
        gcl_rs_mod_info mi;
        if (gcl_cuda_rs_mod_get_info((uint64_t)(uintptr_t)(*module), &mi) == CUDA_SUCCESS &&
            mi.cubin_ptr && !mi.owns_mem &&
            (const uint8_t *)(uintptr_t)mi.cubin_ptr >= (const uint8_t *)buf &&
            (const uint8_t *)(uintptr_t)mi.cubin_ptr < (const uint8_t *)buf + (size_t)sz) {
            size_t cl = mi.cubin_len ? mi.cubin_len : (size_t)((const uint8_t *)buf + (size_t)sz - (const uint8_t *)(uintptr_t)mi.cubin_ptr);
            uint8_t *cp = (uint8_t *)malloc(cl);
            if (cp) {
                memcpy(cp, (const void *)(uintptr_t)mi.cubin_ptr, cl);
                (void)gcl_cuda_rs_mod_set_cubin((uint64_t)(uintptr_t)(*module), (uint64_t)(uintptr_t)cp, cl, 1);
            }
        }
    }
    free(buf);
    NLOG("[nvcuda] cuModuleLoad('%s', sz=%ld) -> %d\n", fname, sz, (int)r);
    return r;
}
DLLEXPORT CUresult cuModuleLoadFatBinary(CUmodule *m, const void *fatCubin) { return cuModuleLoadData(m, fatCubin); }
static uint64_t fnv1a64(const char *s) { return gcl_cuda_rs_fatbin_fnv1a64_cstr((const uint8_t *)s, 4096U); }

static void gcl_bloom_add(uint64_t b[2], uint64_t h) {
    gcl_cuda_rs_bloom_add(b, h);
}

static int gcl_bloom_may_have(const uint64_t b[2], uint64_t h) {
    return gcl_cuda_rs_bloom_may_have(b, h);
}

static void mod_build_sh_ht(CUmodule hmod) {
    gcl_rs_mod_info mi;
    if (gcl_cuda_rs_mod_get_info((uint64_t)(uintptr_t)hmod, &mi) != CUDA_SUCCESS) return;
    if (mi.sh_built || !mi.cubin_ptr) return;
    const uint8_t *b = (const uint8_t *)(uintptr_t)mi.cubin_ptr;
    const Elf64_Ehdr *eh = (const Elf64_Ehdr *)b;
    const Elf64_Shdr *sh = (const Elf64_Shdr *)(b + eh->e_shoff);
    const char *shstr = (const char *)(b + sh[eh->e_shstrndx].sh_offset);
    uint32_t cap = 64;
    while (cap < (uint32_t)eh->e_shnum * 2U + 16U) cap <<= 1;
    gcl_sh_ent *ht = (gcl_sh_ent *)calloc(cap, sizeof(*ht));
    if (!ht) return;
    uint32_t mask = cap - 1;
    uint32_t tcnt = 0;
    const char *single_nm = NULL;
    uint64_t text_bloom[2] = { 0ULL, 0ULL };
    for (uint32_t i = 0; i < (uint32_t)eh->e_shnum; ++i) {
        const char *nm = shstr + sh[i].sh_name;
        if (!nm[0]) continue;
        uint64_t h = fnv1a64(nm);
        uint32_t slot = (uint32_t)h & mask;
        while (ht[slot].idx) slot = (slot + 1) & mask;
        ht[slot].hash = h;
        ht[slot].idx = i + 1;
        if (nm[0] == '.' && nm[1] == 't' && nm[2] == 'e' && nm[3] == 'x' && nm[4] == 't' && nm[5] == '.') {
            const char *fnm = nm + 6;
            uint64_t fh = fnv1a64(fnm);
            gcl_bloom_add(text_bloom, fh);
            if (tcnt == 0) single_nm = fnm;
            tcnt++;
        }
    }
    const char *single_ptr = (tcnt == 1) ? single_nm : NULL;
    (void)gcl_cuda_rs_mod_set_sh_ht((uint64_t)(uintptr_t)hmod, (uint64_t)(uintptr_t)ht, cap, text_bloom, tcnt, (uint64_t)(uintptr_t)single_ptr);
}

static int mod_find_sh(CUmodule hmod, const Elf64_Shdr *sh, const char *shstr, const char *name) {
    gcl_rs_mod_info mi;
    if (gcl_cuda_rs_mod_get_info((uint64_t)(uintptr_t)hmod, &mi) != CUDA_SUCCESS) return -1;
    if (!mi.sh_built) {
        mod_build_sh_ht(hmod);
        if (gcl_cuda_rs_mod_get_info((uint64_t)(uintptr_t)hmod, &mi) != CUDA_SUCCESS) return -1;
    }
    if (!mi.sh_ht_ptr || !mi.sh_cap) return -1;
    const gcl_sh_ent *ht = (const gcl_sh_ent *)(uintptr_t)mi.sh_ht_ptr;
    uint64_t h = fnv1a64(name);
    uint32_t mask = mi.sh_cap - 1;
    uint32_t slot = (uint32_t)h & mask;
    while (ht[slot].idx) {
        if (ht[slot].hash == h) {
            int i = (int)ht[slot].idx - 1;
            if (strcmp(shstr + sh[i].sh_name, name) == 0) return i;
        }
        slot = (slot + 1) & mask;
    }
    return -1;
}

static const char *gcl_lookup_prog_name(int dev, uint32_t pid) {
    if (pid == 0xFFFFU) return "copy";
    if (!pid) return "?";
    const uint8_t *nm = gcl_cuda_rs_mod_lookup_prog_name(dev, pid);
    return nm ? (const char *)nm : "?";
}

static uint64_t g_last_cb3_mod[GCL_MAX_DEVS] = { 0 };
static uint64_t g_last_cb4_mod[GCL_MAX_DEVS] = { 0 };

static void gcl_unload_prog_batch(int dev, const uint64_t *kids, size_t count) {
    if (dev < 0 || dev >= g_ndevs || !kids || !count) return;
    HANDLE h = g_devs[dev].h;
    size_t off = 0U;
    while (off < count) {
        size_t chunk = count - off;
        if (chunk > 1024U) chunk = 1024U;
        if (chunk == 1U) {
            drv_req(h, GCL6_OP_UNLOAD, kids[off], 0, NULL, 0, NULL, NULL);
        } else {
            uint64_t unloaded = 0ULL;
            if (drv_req(h, GCL6_OP_UNLOAD_BATCH, (uint64_t)chunk, 0,
                        kids + off, (uint32_t)(chunk * sizeof(uint64_t)),
                        &unloaded, NULL) != 0) {
                /* Graceful fallback for older KMD without GCL6_OP_UNLOAD_BATCH */
                for (size_t j = 0U; j < chunk; ++j) {
                    drv_req(h, GCL6_OP_UNLOAD, kids[off + j], 0, NULL, 0, NULL, NULL);
                }
            }
        }
        off += chunk;
    }
}

DLLEXPORT CUresult cuModuleUnload(CUmodule hmod) {
    if (!hmod) return CUDA_SUCCESS;
    flush_all_batches();
    uint64_t hm = (uint64_t)(uintptr_t)hmod;
    gcl_rs_mod_free_plan plan;
    memset(&plan, 0, sizeof(plan));
    CUresult rc = (CUresult)gcl_cuda_rs_mod_unload(hm, &plan);
    if (rc != CUDA_SUCCESS) return rc;
    int saved_device = g_cur_dev;
    for (int d = 0; d < GCL_MAX_DEVS; ++d) {
        g_cur_dev = d;
        if (plan.cb3_va[d]) cuMemFree_v2((CUdeviceptr)plan.cb3_va[d]);
        if (plan.cb4_va[d]) cuMemFree_v2((CUdeviceptr)plan.cb4_va[d]);
        if (plan.cb4_cpu[d]) free((void *)(uintptr_t)plan.cb4_cpu[d]);
        if (g_last_cb3_mod[d] == hm) g_last_cb3_mod[d] = 0ULL;
        if (g_last_cb4_mod[d] == hm) g_last_cb4_mod[d] = 0ULL;
    }
    gcl_rs_glob_evict gev[64];
    for (;;) {
        size_t n_ev = gcl_cuda_rs_glob_cache_drain_module(hm, gev, 64U);
        if (!n_ev) break;
        for (size_t i = 0; i < n_ev; ++i) {
            g_cur_dev = gev[i].dev;
            cuMemFree_v2((CUdeviceptr)gev[i].va);
        }
    }
    g_cur_dev = saved_device;
    gcl_rs_mod_unload_item items[64];
    uint64_t batch_kids[1024];
    int batch_dev = -1;
    size_t batch_cnt = 0U;
    for (;;) {
        size_t cnt = gcl_cuda_rs_mod_drain_unloads(plan.retiring_id, items, 64U);
        if (!cnt) break;
        for (size_t i = 0; i < cnt; ++i) {
            if (items[i].prog_id && items[i].dev >= 0 && items[i].dev < g_ndevs) {
                if (batch_cnt > 0U && (items[i].dev != batch_dev || batch_cnt >= 1024U)) {
                    gcl_unload_prog_batch(batch_dev, batch_kids, batch_cnt);
                    batch_cnt = 0U;
                }
                batch_dev = items[i].dev;
                batch_kids[batch_cnt++] = (uint64_t)items[i].prog_id;
            }
            if (items[i].text_owned_ptr) {
                free((void *)(uintptr_t)items[i].text_owned_ptr);
            }
        }
    }
    if (batch_cnt > 0U) {
        gcl_unload_prog_batch(batch_dev, batch_kids, batch_cnt);
    }
    if (plan.comp_buf_ptr) free((void *)(uintptr_t)plan.comp_buf_ptr);
    if (plan.sh_ht_ptr) free((void *)(uintptr_t)plan.sh_ht_ptr);
    if (plan.fn_ht_ptr) free((void *)(uintptr_t)plan.fn_ht_ptr);
    if (plan.owns_mem && plan.cubin_ptr) free((void *)(uintptr_t)plan.cubin_ptr);
    return CUDA_SUCCESS;
}

typedef struct {
    uint32_t st_name; uint8_t st_info, st_other; uint16_t st_shndx;
    uint64_t st_value, st_size;
} gcl_elf64_sym_t;

typedef struct { uint32_t param_bytes, nparams, frame_sz, stack_sz, max_stack_sz, crs_sz, barriers, lmem_bytes; } gcl_rs_elf_info_summary;
extern int32_t gcl_cuda_rs_elf_info_parse_fn(const uint8_t *data, size_t len, uint32_t local_sz, gcl_kparam *out_params, uint32_t max_params, gcl_rs_elf_info_summary *out_summary);
extern int32_t gcl_cuda_rs_elf_info_apply_mod(const uint8_t *nv_info_data, size_t nv_info_len, const uint8_t *symtab_data, size_t symtab_len, size_t sym_entsize, uint16_t target_shndx, uint32_t local_sz, gcl_rs_elf_info_summary *summary);
DLLEXPORT CUresult cuModuleGetGlobal_v2(CUdeviceptr *dptr, size_t *bytes, CUmodule hmod, const char *name);
static uint64_t gcl_reloc_resolve_global(void *ud, const char *sname) {
    CUdeviceptr gva = 0;
    if (sname && sname[0] && cuModuleGetGlobal_v2(&gva, NULL, (CUmodule)ud, sname) == CUDA_SUCCESS && gva) {
        return (uint64_t)gva;
    }
    return 0ULL;
}
static CUresult gcl_mod_get_function_exact(CUfunction *hfunc, CUmodule hmod, const char *name);

DLLEXPORT CUresult cuModuleGetFunction(CUfunction *hfunc, CUmodule hmod, const char *name) {
    CUresult r = gcl_mod_get_function_exact(hfunc, hmod, name);
    if (r == CUDA_ERROR_NOT_FOUND && name && gcl_ptx_cutlass_mode() != 0) {
        size_t nlen = strlen(name);
        char alt[1040];
        size_t alen = 0;
        if (gcl_cuda_rs_ptx_alt_symbol((const uint8_t *)name, nlen, 1, (uint8_t *)alt, sizeof(alt) - 1, &alen) == 0) {
            alt[alen] = '\0';
            r = gcl_mod_get_function_exact(hfunc, hmod, alt);
        }
        if (r == CUDA_ERROR_NOT_FOUND &&
            gcl_cuda_rs_ptx_alt_symbol((const uint8_t *)name, nlen, 2, (uint8_t *)alt, sizeof(alt) - 1, &alen) == 0) {
            alt[alen] = '\0';
            r = gcl_mod_get_function_exact(hfunc, hmod, alt);
        }
    }
    return r;
}

static CUresult gcl_mod_get_function_exact(CUfunction *hfunc, CUmodule hmod, const char *name) {
    NLOG("[nvcuda] cuModuleGetFunction(%s)\n", name ? name : "?");
    if (!hfunc || !hmod || !name || !g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    uint64_t hm = (uint64_t)(uintptr_t)hmod;
    gcl_rs_mod_info mi;
    CUresult mrc = (CUresult)gcl_cuda_rs_mod_get_info(hm, &mi);
    if (mrc != CUDA_SUCCESS) return mrc;
    if (!mi.cubin_ptr && mi.comp_buf_ptr) {
        mod_ensure_cubin(hmod);
        if (gcl_cuda_rs_mod_get_info(hm, &mi) != CUDA_SUCCESS) return CUDA_ERROR_INVALID_HANDLE;
    }
    if (!mi.cubin_ptr) {
        return CUDA_ERROR_NOT_FOUND;
    }
    if (!mi.sh_built) {
        mod_build_sh_ht(hmod);
        if (gcl_cuda_rs_mod_get_info(hm, &mi) != CUDA_SUCCESS) return CUDA_ERROR_INVALID_HANDLE;
    }
    if (!mi.text_cnt) {
        if (nlog_enabled()) { fprintf(stderr, "[nvcuda] getFn MISS text_cnt=0 name=%s\n", name); fflush(stderr); }
        return CUDA_ERROR_NOT_FOUND;
    }
    if (mi.single_text_name_ptr) {
        const char *st = (const char *)(uintptr_t)mi.single_text_name_ptr;
        if (strcmp(st, name) != 0) {
            if (nlog_enabled()) { fprintf(stderr, "[nvcuda] getFn MISS single='%s' != '%s'\n", st, name); fflush(stderr); }
            return CUDA_ERROR_NOT_FOUND;
        }
    } else {
        uint64_t nh = fnv1a64(name);
        if (!gcl_bloom_may_have(mi.text_bloom, nh)) {
            if (nlog_enabled()) { fprintf(stderr, "[nvcuda] getFn MISS bloom name=%s (tcnt=%u)\n", name, mi.text_cnt); fflush(stderr); }
            return CUDA_ERROR_NOT_FOUND;
        }
    }
    size_t nlen = strlen(name);
    uint64_t cached_fh = 0ULL;
    if (gcl_cuda_rs_mod_func_find(hm, g_cur_dev, (const uint8_t *)name, nlen, &cached_fh) == CUDA_SUCCESS && cached_fh) {
        *hfunc = (CUfunction)(uintptr_t)cached_fh;
        return CUDA_SUCCESS;
    }
    const uint8_t *b = (const uint8_t *)(uintptr_t)mi.cubin_ptr;
    const Elf64_Ehdr *eh = (const Elf64_Ehdr *)b;
    const Elf64_Shdr *sh = (const Elf64_Shdr *)(b + eh->e_shoff);
    const char *shstr = (const char *)(b + sh[eh->e_shstrndx].sh_offset);
    char tname[1060], sname[1060], lname[1060], iname[1060], c2name[1060];
    snprintf(tname, sizeof(tname), ".text.%s", name);
    int ti = mod_find_sh(hmod, sh, shstr, tname);
    if (ti < 0) {
        if (nlog_enabled()) {
            fprintf(stderr, "[nvcuda] getFn MISS name=%s\n", name);
            fflush(stderr);
        }
        return CUDA_ERROR_NOT_FOUND;
    }
    snprintf(sname, sizeof(sname), ".nv.shared.%s", name);
    snprintf(lname, sizeof(lname), ".nv.local.%s", name);
    snprintf(iname, sizeof(iname), ".nv.info.%s", name);
    snprintf(c2name, sizeof(c2name), ".nv.constant2.%s", name);

    const uint8_t *text = b + sh[ti].sh_offset;
    size_t text_sz = (size_t)sh[ti].sh_size;
    int text_owned = 0;
    uint32_t fn_regs = sh[ti].sh_info >> 24;
    uint32_t fn_shmem = 0U;
    const uint8_t *c2 = NULL;
    size_t c2_sz = 0;
    uint32_t local_sz = 0, frame_sz = 0, stack_sz = 0, max_stack_sz = 0, crs_sz = 0;
    const char *dk_ei = getenv("GCL6_DUMP_KERN");
    int log_ei = (dk_ei && dk_ei[0] && strstr(name, dk_ei)) ? 1 : 0;
    int si = mod_find_sh(hmod, sh, shstr, sname);
    if (si >= 0) fn_shmem = (uint32_t)sh[si].sh_size;
    int li = mod_find_sh(hmod, sh, shstr, lname);
    if (li >= 0) local_sz = (uint32_t)sh[li].sh_size;
    int c2i = mod_find_sh(hmod, sh, shstr, c2name);
    if (c2i >= 0) { c2 = b + sh[c2i].sh_offset; c2_sz = (size_t)sh[c2i].sh_size; }
    int ii = mod_find_sh(hmod, sh, shstr, iname);
    gcl_kparam kp[256];
    memset(kp, 0, sizeof(kp));
    gcl_rs_elf_info_summary ei_sum = { 0 };
    ei_sum.barriers = 1U;
    uint32_t param_cbank_off = 0x160U;
    if (ii >= 0) {
        gcl_cuda_rs_elf_info_parse_fn(b + sh[ii].sh_offset, (size_t)sh[ii].sh_size, local_sz, kp, 256U, &ei_sum);
        param_cbank_off = gcl_cuda_rs_elf_info_param_cbank_off(b + sh[ii].sh_offset, (size_t)sh[ii].sh_size);
    }
    {
        int mi_sec = mod_find_sh(hmod, sh, shstr, ".nv.info");
        int symi = -1;
        for (int s = 0; s < eh->e_shnum; s++) {
            if (sh[s].sh_type == 2 /* SHT_SYMTAB */) { symi = s; break; }
        }
        if (mi_sec >= 0 && symi >= 0 && sh[symi].sh_entsize >= sizeof(gcl_elf64_sym_t)) {
            gcl_cuda_rs_elf_info_apply_mod(b + sh[mi_sec].sh_offset, (size_t)sh[mi_sec].sh_size,
                                           b + sh[symi].sh_offset, (size_t)sh[symi].sh_size,
                                           (size_t)sh[symi].sh_entsize, (uint16_t)ti, local_sz, &ei_sum);
        }
    }
    uint32_t fn_nparams = ei_sum.nparams;
    uint32_t fn_param_bytes = ei_sum.param_bytes;
    uint32_t fn_barriers = ei_sum.barriers ? ei_sum.barriers : 1U;
    uint32_t fn_lmem = ei_sum.lmem_bytes;
    frame_sz = ei_sum.frame_sz;
    stack_sz = ei_sum.stack_sz;
    max_stack_sz = ei_sum.max_stack_sz;
    crs_sz = ei_sum.crs_sz;
    if (ii < 0 && local_sz > 0U && fn_lmem == 0U) {
        uint64_t tl = (local_sz > 0x00fffda0U) ? 0x00fffda0U : local_sz;
        fn_lmem = (uint32_t)((tl + 31ULL) & ~31ULL);
    }
    if (log_ei) {
        fprintf(stderr, "[EI-SUM] %s loc=%u fr=%u min=%u max=%u crs=%u -> lmem=%u sh=%u c2=%zu regs=%u bar=%u\n",
                name, local_sz, frame_sz, stack_sz, max_stack_sz, crs_sz, fn_lmem, fn_shmem, c2_sz, fn_regs, fn_barriers);
        fflush(stderr);
    }
    /* Apply .rel.text.<name> / .rela.text.<name> SASS relocations via Rust gcl_cuda_rs */
    {
        char rname[1068];
        snprintf(rname, sizeof(rname), ".rel.text.%s", name);
        int ri = mod_find_sh(hmod, sh, shstr, rname);
        int is_rela = 0;
        if (ri < 0) {
            snprintf(rname, sizeof(rname), ".rela.text.%s", name);
            ri = mod_find_sh(hmod, sh, shstr, rname);
            is_rela = 1;
        }
        if (ri >= 0 && sh[ri].sh_size > 0 && sh[ri].sh_link < eh->e_shnum) {
            const Elf64_Shdr *symsh = &sh[sh[ri].sh_link];
            if (symsh->sh_link < eh->e_shnum && symsh->sh_entsize >= sizeof(gcl_elf64_sym_t)) {
                const Elf64_Shdr *strsh = &sh[symsh->sh_link];
                uint8_t *patched = (uint8_t *)malloc(text_sz);
                if (patched) {
                    memcpy(patched, text, text_sz);
                    uint32_t n_applied = gcl_cuda_rs_patch_sass_relocs(
                        b + sh[ri].sh_offset, (size_t)sh[ri].sh_size, (size_t)sh[ri].sh_entsize, is_rela,
                        b + symsh->sh_offset, (size_t)symsh->sh_size, (size_t)symsh->sh_entsize,
                        b + strsh->sh_offset, (size_t)strsh->sh_size,
                        patched, text_sz, gcl_reloc_resolve_global, (void *)hmod);
                    if (n_applied > 0) {
                        text = patched;
                        text_owned = 1;
                        NLOG("[nvcuda] .rel.text patched %u relocs for %s\n", n_applied, name);
                    } else {
                        free(patched);
                    }
                }
            }
        }
    }
    gcl_rs_func_spec spec;
    memset(&spec, 0, sizeof(spec));
    spec.mod_handle = hm;
    spec.text_ptr = (uint64_t)(uintptr_t)text;
    spec.text_sz = text_sz;
    spec.c2_ptr = (uint64_t)(uintptr_t)c2;
    spec.c2_sz = c2_sz;
    spec.dev = g_cur_dev;
    spec.text_owned = text_owned;
    spec.regs = fn_regs;
    spec.shmem = fn_shmem;
    spec.lmem = fn_lmem;
    spec.param_bytes = fn_param_bytes;
    spec.param_cbank_off = param_cbank_off;
    spec.barriers = fn_barriers;
    spec.nparams = fn_nparams;
    gcl_rs_func_info finfo;
    memset(&finfo, 0, sizeof(finfo));
    CUresult frc = (CUresult)gcl_cuda_rs_mod_func_create(&spec, (const uint8_t *)name, nlen, kp, &finfo);
    if (frc != CUDA_SUCCESS) {
        if (text_owned) free((void *)text);
        return frc;
    }
    *hfunc = (CUfunction)(uintptr_t)finfo.handle;
    return CUDA_SUCCESS;
}

static void mod_ensure_cb34(CUmodule hmod, int dev);
static void mod_prewarm_batch(CUmodule hmod, int dev) {
    uint64_t hm = (uint64_t)(uintptr_t)hmod;
    gcl_rs_mod_info mi;
    if (!hmod || dev < 0 || dev >= g_ndevs || getenv("GCL6_NO_PREWARM")) return;
    if (gcl_cuda_rs_mod_get_info(hm, &mi) != CUDA_SUCCESS || !mi.cubin_ptr || mi.cubin_len > (4U << 20)) return;
    if (!mi.sh_built) {
        mod_build_sh_ht(hmod);
        if (gcl_cuda_rs_mod_get_info(hm, &mi) != CUDA_SUCCESS) return;
    }
    /* Only pre-warm compact/medium modules (2..64 kernels, total <= 4 MiB); skip giant cuBLAS fatbins! */
    if (mi.text_cnt < 2U || mi.text_cnt > 64U) return;
    mod_ensure_cb34(hmod, dev);
    const uint8_t *b = (const uint8_t *)(uintptr_t)mi.cubin_ptr;
    const Elf64_Ehdr *eh = (const Elf64_Ehdr *)b;
    const Elf64_Shdr *sh = (const Elf64_Shdr *)(b + eh->e_shoff);
    const char *shstr = (const char *)(b + sh[eh->e_shstrndx].sh_offset);
    gcl_rs_func_info fns[64];
    uint32_t nf = 0U;
    size_t total_payload = 0U;
    int old_dev = g_cur_dev;
    g_cur_dev = dev;
    for (int i = 0; i < eh->e_shnum && nf < 64U; i++) {
        const char *nm = shstr + sh[i].sh_name;
        if (strncmp(nm, ".text.", 6) != 0 || sh[i].sh_size == 0) continue;
        CUfunction hf = NULL;
        gcl_rs_func_info fi;
        if (cuModuleGetFunction(&hf, hmod, nm + 6) == CUDA_SUCCESS && hf &&
            gcl_cuda_rs_mod_func_get_info((uint64_t)(uintptr_t)hf, &fi) == CUDA_SUCCESS) {
            uint32_t pid_d = 0U;
            (void)gcl_cuda_rs_mod_func_get_loaded_dev(fi.handle, dev, &pid_d, NULL, NULL);
            if (!pid_d && fi.text_ptr && fi.text_sz > 0 && fi.text_sz <= 4194304U && fi.c2_sz <= 65536U) {
                fns[nf++] = fi;
                total_payload += fi.text_sz + fi.c2_sz;
                if (total_payload > (4U << 20)) { nf = 0U; break; }
            }
        }
    }
    g_cur_dev = old_dev;
    if (nf < 2U) return;
    uint32_t table_bytes = nf * (uint32_t)sizeof(GCL6_LOAD_BATCH_ITEM);
    uint32_t total_bytes = table_bytes + (uint32_t)total_payload;
    uint8_t *blob = (uint8_t *)malloc(total_bytes);
    if (!blob) return;
    GCL6_LOAD_BATCH_ITEM *items = (GCL6_LOAD_BATCH_ITEM *)blob;
    uint32_t off = table_bytes;
    for (uint32_t k = 0; k < nf; k++) {
        memset(&items[k], 0, sizeof(items[k]));
        items[k].text_off = off;
        items[k].text_len = (uint32_t)fns[k].text_sz;
        memcpy(blob + off, (const void *)(uintptr_t)fns[k].text_ptr, fns[k].text_sz);
        off += (uint32_t)fns[k].text_sz;
        if (fns[k].c2_ptr && fns[k].c2_sz > 0) {
            items[k].c2_off = off;
            items[k].c2_len = (uint32_t)fns[k].c2_sz;
            memcpy(blob + off, (const void *)(uintptr_t)fns[k].c2_ptr, fns[k].c2_sz);
            off += (uint32_t)fns[k].c2_sz;
        }
    }
    gcl_rs_mod_dev_const dc_mod;
    memset(&dc_mod, 0, sizeof(dc_mod));
    (void)gcl_cuda_rs_mod_get_dev_const(hm, dev, &dc_mod);
    uint64_t lbhdr[8] = {
        GCL6_MAGIC, GCL6_OP_LOAD_BATCH, (uint64_t)nf, 0ULL,
        dc_mod.cb3_va, (uint64_t)dc_mod.cb3_sz, dc_mod.cb4_va, (uint64_t)dc_mod.cb4_sz
    };
    uint64_t lbrep[8] = { 0 };
    if (drv_req_hdr(g_devs[dev].h, lbhdr, blob, total_bytes, lbrep) == 0 && lbrep[2] == nf) {
        for (uint32_t k = 0; k < nf; k++) {
            (void)gcl_cuda_rs_mod_func_set_loaded_dev(fns[k].handle, dev, items[k].prog_id, items[k].code_va, items[k].cb2_va);
        }
        NLOG("[nvcuda] mod_prewarm_batch: loaded %u kernels (%u KiB) in 1 IOCTL\n", nf, total_bytes >> 10);
    }
    free(blob);
}

DLLEXPORT CUresult cuModuleGetGlobal_v2(CUdeviceptr *dptr, size_t *bytes, CUmodule hmod, const char *name);
static void mod_ensure_cb3(CUmodule hmod, int dev) {
    uint64_t hm = (uint64_t)(uintptr_t)hmod;
    gcl_rs_mod_info mi;
    if (!hmod || dev < 0 || dev >= g_ndevs) return;
    if (gcl_cuda_rs_mod_get_info(hm, &mi) != CUDA_SUCCESS || !mi.cubin_ptr) return;
    gcl_rs_mod_dev_const dc_mod;
    if (gcl_cuda_rs_mod_get_dev_const(hm, dev, &dc_mod) != CUDA_SUCCESS) return;
    if (!dc_mod.cb3_checked) {
        dc_mod.cb3_checked = 1;
        const uint8_t *b = (const uint8_t *)(uintptr_t)mi.cubin_ptr;
        const Elf64_Ehdr *eh = (const Elf64_Ehdr *)b;
        const Elf64_Shdr *sh = (const Elf64_Shdr *)(b + eh->e_shoff);
        const char *shstr = (const char *)(b + sh[eh->e_shstrndx].sh_offset);
        int c3i = mod_find_sh(hmod, sh, shstr, ".nv.constant3");
        if (c3i >= 0 && sh[c3i].sh_size > 0 && sh[c3i].sh_size <= 65536) {
            dc_mod.cb3_ptr = (uint64_t)(uintptr_t)(b + sh[c3i].sh_offset);
            dc_mod.cb3_sz = (size_t)sh[c3i].sh_size;
            int old_dev = g_cur_dev;
            g_cur_dev = dev;
            CUdeviceptr dcb = 0;
            size_t alloc_sz = (size_t)gcl_cuda_rs_cb_align((uint32_t)dc_mod.cb3_sz);
            if (alloc_sz && cuMemAlloc_v2(&dcb, alloc_sz) == CUDA_SUCCESS && dcb) {
                if (cuMemcpyHtoD_v2(dcb, (const void *)(uintptr_t)dc_mod.cb3_ptr, dc_mod.cb3_sz) == CUDA_SUCCESS) {
                    dc_mod.cb3_va = (uint64_t)dcb;
                } else {
                    cuMemFree_v2(dcb);
                }
            }
            g_cur_dev = old_dev;
        }
        (void)gcl_cuda_rs_mod_set_dev_const(hm, dev, &dc_mod);
    }
}

#define GCL_COND_SLAB_MAX 4096U
/* Pure-Rust conditional graph helpers linked from win/gcl_cuda_rs */
extern int gcl_cuda_rs_cond_valid_flags(uint32_t flags);
extern int gcl_cuda_rs_cond_valid_node(uint64_t handle, uint32_t ctype, uint32_t size);
extern int gcl_cuda_rs_cond_handle_offset(uint64_t handle, uint64_t slab_va, uint32_t *out_off);
extern uint32_t gcl_cuda_rs_cond_select_body(uint32_t ctype, uint32_t size, uint32_t val);
extern uint32_t gcl_cuda_rs_cond_max_while_iters(void);
extern int gcl_cuda_rs_cond_stub(int cc_major, int cc_minor, const uint8_t **out_ptr, uint32_t *out_len);

static uint64_t gcl_ensure_cond_stub(int dev) {
    if (dev < 0 || dev >= g_ndevs) return 0ULL;
    gcl_drv_dev *dc = &g_devs[dev];
    if (dc->cond_stub_tried) return dc->cond_stub_va;
    dc->cond_stub_tried = 1;
    const uint8_t *stub = NULL;
    uint32_t stub_sz = 0;
    if (!gcl_cuda_rs_cond_stub(dc->cc_major, dc->cc_minor, &stub, &stub_sz) || !stub || !stub_sz) return 0ULL;
    uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_LOAD, 1ULL, 0ULL, 0ULL, 0ULL, 0ULL, 0ULL };
    uint64_t rep[8] = { 0 };
    if (drv_req_hdr(dc->h, hdr, stub, stub_sz, rep) == 0 && rep[2] && rep[3]) {
        dc->cond_stub_va = rep[3];
        NLOG("[nvcuda] dev=%d cond stub loaded sm_%d%d va=0x%llx (%u B)\n",
             dev, dc->cc_major, dc->cc_minor, (unsigned long long)dc->cond_stub_va, stub_sz);
    }
    return dc->cond_stub_va;
}
/* Resolving a CB4 relocation can itself request a constant symbol. */
typedef struct { CUmodule m; int dev; } gcl_cb4_reloc_ctx;
static uint64_t gcl_cb4_resolve_sym(void *ud, const char *sname) {
    gcl_cb4_reloc_ctx *ctx = (gcl_cb4_reloc_ctx *)ud;
    if (!ctx || !sname) return 0ULL;
    if (strcmp(sname, "cudaGraphSetConditional") == 0) {
        return gcl_ensure_cond_stub(ctx->dev);
    }
    CUdeviceptr gva = 0;
    (void)cuModuleGetGlobal_v2(&gva, NULL, ctx->m, sname);
    return (uint64_t)gva;
}
static void mod_ensure_cb34(CUmodule hmod, int dev) {
    uint64_t hm = (uint64_t)(uintptr_t)hmod;
    gcl_rs_mod_info mi;
    if (!hmod || dev < 0 || dev >= g_ndevs) return;
    if (gcl_cuda_rs_mod_get_info(hm, &mi) != CUDA_SUCCESS || !mi.cubin_ptr) return;
    mod_ensure_cb3(hmod, dev);
    gcl_rs_mod_dev_const dc_mod;
    if (gcl_cuda_rs_mod_get_dev_const(hm, dev, &dc_mod) != CUDA_SUCCESS) return;
    if (!dc_mod.cb4_checked) {
        dc_mod.cb4_checked = 1;
        const uint8_t *b = (const uint8_t *)(uintptr_t)mi.cubin_ptr;
        const Elf64_Ehdr *eh = (const Elf64_Ehdr *)b;
        const Elf64_Shdr *sh = (const Elf64_Shdr *)(b + eh->e_shoff);
        const char *shstr = (const char *)(b + sh[eh->e_shstrndx].sh_offset);
        int c4i = mod_find_sh(hmod, sh, shstr, ".nv.constant4");
        if (c4i >= 0 && sh[c4i].sh_size > 0 && sh[c4i].sh_size <= 65536) {
            uint8_t *buf = (uint8_t *)malloc((size_t)sh[c4i].sh_size);
            if (buf) {
                memcpy(buf, b + sh[c4i].sh_offset, (size_t)sh[c4i].sh_size);
                int rli = mod_find_sh(hmod, sh, shstr, ".rel.nv.constant4");
                int rai = mod_find_sh(hmod, sh, shstr, ".rela.nv.constant4");
                int ri = (rli >= 0) ? rli : rai;
                int is_rela = (rli < 0 && rai >= 0);
                int nrel_ok = 0;
                int old_dev = g_cur_dev;
                g_cur_dev = dev;
                if (ri >= 0 && sh[ri].sh_link < eh->e_shnum) {
                    const Elf64_Shdr *symsh = &sh[sh[ri].sh_link];
                    if (symsh->sh_link < eh->e_shnum && symsh->sh_entsize >= sizeof(gcl_elf64_sym_t)) {
                        const Elf64_Shdr *strsh = &sh[symsh->sh_link];
                        gcl_cb4_reloc_ctx rctx = { hmod, dev };
                        nrel_ok = (int)gcl_cuda_rs_patch_cb4_relocs(
                            b + sh[ri].sh_offset, (size_t)sh[ri].sh_size, (size_t)sh[ri].sh_entsize, is_rela,
                            b + symsh->sh_offset, (size_t)symsh->sh_size, (size_t)symsh->sh_entsize,
                            b + strsh->sh_offset, (size_t)strsh->sh_size,
                            buf, (size_t)sh[c4i].sh_size, gcl_cb4_resolve_sym, &rctx);
                    }
                }
                dc_mod.cb4_ptr = (uint64_t)(uintptr_t)buf;
                dc_mod.cb4_sz = (size_t)sh[c4i].sh_size;
                {
                    CUdeviceptr dcb = 0;
                    size_t alloc_sz = (size_t)gcl_cuda_rs_cb_align((uint32_t)dc_mod.cb4_sz);
                    if (alloc_sz && cuMemAlloc_v2(&dcb, alloc_sz) == CUDA_SUCCESS && dcb) {
                        if (cuMemcpyHtoD_v2(dcb, buf, dc_mod.cb4_sz) == CUDA_SUCCESS) {
                            dc_mod.cb4_va = (uint64_t)dcb;
                        } else {
                            cuMemFree_v2(dcb);
                        }
                    }
                }
                g_cur_dev = old_dev;
                NLOG("[nvcuda] CB4 per-mod VRAM va=0x%llx sz=%zu relocs=%d\n", (unsigned long long)dc_mod.cb4_va, dc_mod.cb4_sz, nrel_ok);
            }
        }
        (void)gcl_cuda_rs_mod_set_dev_const(hm, dev, &dc_mod);
    }
}

static CUresult ensure_prog_loaded_dev(CUfunction hfunc, int dev) {
    uint64_t fh = (uint64_t)(uintptr_t)hfunc;
    gcl_rs_func_info fi;
    CUresult rc0 = (CUresult)gcl_cuda_rs_mod_func_get_info(fh, &fi);
    if (rc0 != CUDA_SUCCESS) return rc0;
    if (dev < 0 || dev >= g_ndevs) dev = (fi.dev >= 0 && fi.dev < g_ndevs) ? fi.dev : 0;
    CUmodule hmod = (CUmodule)(uintptr_t)fi.mod_handle;
    gcl_rs_mod_dev_const dc_mod;
    memset(&dc_mod, 0, sizeof(dc_mod));
    if (fi.mod_handle && g_ndevs > 0) {
        gcl_rs_mod_info mi;
        if (gcl_cuda_rs_mod_get_info(fi.mod_handle, &mi) == CUDA_SUCCESS && mi.cubin_ptr) {
            mod_ensure_cb34(hmod, dev);
            (void)gcl_cuda_rs_mod_get_dev_const(fi.mod_handle, dev, &dc_mod);
            if (dc_mod.cb3_ptr && !dc_mod.cb3_va) {
                if (g_last_cb3_mod[dev] != fi.mod_handle) {
                    if (g_devs[dev].nbatch) flush_dev_batch(dev);
                    drv_req(g_devs[dev].h, GCL6_OP_SET_CB3, 0, 0, (void *)(uintptr_t)dc_mod.cb3_ptr, (uint32_t)dc_mod.cb3_sz, NULL, NULL);
                    g_last_cb3_mod[dev] = fi.mod_handle;
                    g_devs[dev].um_dirty = 1;
                }
            }
            if (dc_mod.cb4_ptr && !dc_mod.cb4_va) {
                if (g_last_cb4_mod[dev] != fi.mod_handle) {
                    if (g_devs[dev].nbatch) flush_dev_batch(dev);
                    drv_req(g_devs[dev].h, GCL6_OP_SET_CB4, 0, 0, (void *)(uintptr_t)dc_mod.cb4_ptr, (uint32_t)dc_mod.cb4_sz, NULL, NULL);
                    g_last_cb4_mod[dev] = fi.mod_handle;
                    g_devs[dev].um_dirty = 1;
                }
            }
        }
    }
    uint32_t pid_d = 0U;
    uint64_t cva_d = 0ULL, cb2_d = 0ULL;
    if (gcl_cuda_rs_mod_func_get_loaded_dev(fh, dev, &pid_d, &cva_d, &cb2_d) == CUDA_SUCCESS && pid_d) {
        return CUDA_SUCCESS;
    }
    if (dev == fi.dev && fi.prog_id) {
        (void)gcl_cuda_rs_mod_func_set_loaded_dev(fh, dev, fi.prog_id, fi.code_va, fi.cb2_va);
        return CUDA_SUCCESS;
    }
    uint64_t load_rep[8] = { 0 };
    uint64_t c3va = dc_mod.cb3_va, c3sz = c3va ? (uint64_t)dc_mod.cb3_sz : 0ULL;
    uint64_t c4va = dc_mod.cb4_va, c4sz = c4va ? (uint64_t)dc_mod.cb4_sz : 0ULL;
    int rc;
    if (fi.c2_ptr && fi.c2_sz > 0 && fi.c2_sz <= 65536 && fi.text_sz <= 4194304) {
        uint8_t *tmp = (uint8_t *)malloc(fi.text_sz + fi.c2_sz);
        if (!tmp) return CUDA_ERROR_OUT_OF_MEMORY;
        memcpy(tmp, (const void *)(uintptr_t)fi.text_ptr, fi.text_sz);
        memcpy(tmp + fi.text_sz, (const void *)(uintptr_t)fi.c2_ptr, fi.c2_sz);
        uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_LOAD, 1ULL, fi.c2_sz, c3va, c3sz, c4va, c4sz };
        rc = drv_req_hdr(g_devs[dev].h, hdr, tmp, (uint32_t)(fi.text_sz + fi.c2_sz), load_rep);
        free(tmp);
    } else {
        uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_LOAD, 1ULL, 0ULL, c3va, c3sz, c4va, c4sz };
        rc = drv_req_hdr(g_devs[dev].h, hdr, (const void *)(uintptr_t)fi.text_ptr, (uint32_t)fi.text_sz, load_rep);
    }
    if (rc != 0 || !load_rep[2]) {
        fprintf(stderr, "[nvcuda] OP_LOAD fail dev=%d fn=%s text=%zu c2=%zu rc=%d\n",
                dev, gcl_fn_name(hfunc), fi.text_sz, fi.c2_sz, rc);
        fflush(stderr);
        return CUDA_ERROR_UNKNOWN;
    }
    (void)gcl_cuda_rs_mod_func_set_loaded_dev(fh, dev, (uint32_t)load_rep[2], load_rep[3], load_rep[4]);
    if (!load_rep[3]) {
        fprintf(stderr, "[nvcuda] CODE_ARENA_MISS dev=%d pid=%u fn=%s text=%zu c2=%zu\n",
                dev, (uint32_t)load_rep[2], gcl_fn_name(hfunc), fi.text_sz, fi.c2_sz);
        fflush(stderr);
    }
    return CUDA_SUCCESS;
}
static CUresult ensure_prog_loaded(CUfunction hfunc) {
    gcl_rs_func_info fi;
    CUresult rc = (CUresult)gcl_cuda_rs_mod_func_get_info((uint64_t)(uintptr_t)hfunc, &fi);
    if (rc != CUDA_SUCCESS) return rc;
    return ensure_prog_loaded_dev(hfunc, (g_cur_dev >= 0 && g_cur_dev < g_ndevs) ? g_cur_dev : fi.dev);
}

/* static int g_capturing defined earlier */
static __declspec(thread) uint32_t g_cap_ev_rec = 0, g_cap_ev_wait = 0;
static __declspec(thread) uintptr_t g_cap_streams[32];
static __declspec(thread) int32_t g_cap_stream_last[32];
static __declspec(thread) int32_t g_cap_stream_xdep[32];
static __declspec(thread) uint32_t g_cap_nstreams = 0;
static __declspec(thread) uint8_t g_cap_node_sidx[4096];
static int gcl_is_capturing(CUstream stream) {
    if (g_capturing) {
        for (uint32_t i = 0; i < g_cap_nstreams; ++i)
            if (g_cap_streams[i] == (uintptr_t)stream) return 1;
    }
    return 0;
}
static uint8_t gcl_cap_track_stream(CUstream h) {
    uintptr_t v = (uintptr_t)h;
    for (uint32_t i = 0; i < g_cap_nstreams; ++i) if (g_cap_streams[i] == v) return (uint8_t)i;
    if (g_cap_nstreams < 32) {
        uint32_t idx = g_cap_nstreams++;
        g_cap_streams[idx] = v;
        g_cap_stream_last[idx] = -1;
        g_cap_stream_xdep[idx] = -1;
        return (uint8_t)idx;
    }
    return 31;
}
static void gcl_capture_push(const GCL6_LAUNCH_EX *ex, CUfunction fn, unsigned int dyn_shmem, int dev, CUstream hStream);
static void gcl_capture_push_ext(const GCL6_LAUNCH_EX *ex, CUfunction fn, unsigned int dyn_shmem, int dev, CUstream hStream, uint8_t *blob, uint32_t blob_len);

/* Keep the selected slot private until all launch descriptors are complete.
 * flush_dev_batch resets nbatch before consuming the array. */
/* Optional one-shot check for a routing table with the explicitly selected
 * kernel ABI: pointer array followed by three int32 index arrays. */
static void gcl_probe_routing(int dev, CUfunction fnh, const GCL6_LAUNCH_EX *ex) {
    static volatile LONG sampled;
    const char *selected=getenv("GCL6_PROBE_ROUTING");
    const char *fname = gcl_fn_name(fnh);
    if (!selected || strcmp(selected, fname) || ex->param_bytes<32 ||
        InterlockedCompareExchange(&sampled,1,0)) return;
    if (dev!=g_cur_dev || g_devs[dev].hw_pending || g_devs[dev].nbatch) {
        fprintf(stderr,"[route] skipped busy device\n");
        return;
    }
    for (unsigned j=0;j<4;++j) {
        uint64_t va,offset=0;
        memcpy(&va,ex->params+8*j,8);
        gcl_drv_buf *b=find_buf_dev(va,dev,&offset);
        if (!b || offset>=b->len || b->len-offset<64) continue;
        __declspec(align(16)) uint32_t v[16]={0};
        CUresult rc=cuMemcpyDtoH_v2(v,va,sizeof(v));
        fprintf(stderr,"[route] dev=%d arg=%u id=%u off=%llu len=%zu rc=%d",dev,j,b->id,
                (unsigned long long)offset,b->len,(int)rc);
        if (!rc) {
            if (j) {
                for (int k=0;k<16;k++) fprintf(stderr," %d",(int32_t)v[k]);
            } else {
                for (int k=0;k<8;k++) {
                    uint64_t addr=0,ofs=0;
                    memcpy(&addr,v+2*k,8);
                    gcl_drv_buf *p=find_buf_dev(addr,dev,&ofs);
                    fprintf(stderr," %llx:%u+%llx",(unsigned long long)addr,p?p->id:0,(unsigned long long)ofs);
                }
            }
        }
        fputc('\n',stderr);
    }
    fflush(stderr);
}

static void gcl_trace_args(int dev, CUstream stream, const char *name, const GCL6_LAUNCH_EX *ex);
static CUresult gcl_enqueue_kernel_locked(gcl_drv_dev *dc, int ldev, CUfunction fnh,
    const gcl_rs_func_launch_prep *prep, const gcl_kparam *kp, const char *fn_name,
    unsigned int gx, unsigned int gy, unsigned int gz,
    unsigned int bx, unsigned int by, unsigned int bz,
    unsigned int sharedMemBytes, CUstream hStream, void **kernelParams, void **extra) {
    const gcl_rs_func_info *fn = &prep->info;
    if (dc->d2d_q_cnt) { CUresult dr = flush_dev_d2d_q(ldev); if (dr != CUDA_SUCCESS) return dr; }
    if (dc->w32_cnt) { CUresult wr = flush_dev_w32_why(ldev, 6); if (wr != CUDA_SUCCESS) return wr; }
    if (dc->nbatch >= (GCL_MAX_BATCH / 2U)) {
        CUresult r = flush_dev_batch(ldev);
        if (r != CUDA_SUCCESS) return r;
    }
    uint32_t pid_dev = prep->prog_id_dev;
    uint64_t code_va_dev = prep->code_va_dev, cb2_va_dev = prep->cb2_va_dev;
    GCL6_LAUNCH_EX *ex = &dc->batch[dc->nbatch];
    ex->magic = GCL6_MAGIC;
    ex->grid[0] = gx; ex->grid[1] = gy; ex->grid[2] = gz;
    ex->block[0] = bx; ex->block[1] = by; ex->block[2] = bz;
    ex->shared_bytes = fn->shmem + sharedMemBytes;
    ex->regs = gcl_pack_launch_regs(fn, ex->shared_bytes);
    ex->lmem_bytes = fn->lmem;
    ex->prog_id = pid_dev;
    ex->buf_count = 0;
    /* Extended-CB0 kernels (>4 KiB params or cboff!=0x160) require UM GPFIFO.
     * Flush any prior batch first so LMEM/state are already published in um_state. */
    if ((fn->param_cbank_off != 0x160U || fn->param_bytes > 4096U) && !gcl_is_capturing(hStream) && dc->nbatch > 0U) {
        if (flush_dev_batch(ldev) != 0) return (CUresult)719;
        ex = &dc->batch[dc->nbatch];
        memset(ex, 0, sizeof(*ex));
        ex->magic = GCL6_MAGIC;
        ex->prog_id = pid_dev;
        ex->grid[0] = gx; ex->grid[1] = gy; ex->grid[2] = gz;
        ex->block[0] = bx; ex->block[1] = by; ex->block[2] = bz;
        ex->shared_bytes = fn->shmem + sharedMemBytes;
        ex->regs = gcl_cuda_rs_qmd_pack_launch_regs(fn->regs, fn->barriers, fn->smem_carveout, fn->max_dyn_smem, ex->shared_bytes);
        ex->lmem_bytes = fn->lmem;
    }
    dc->batch_ext_cb_va[dc->nbatch] = 0ULL;
    dc->batch_ext_cb_sz[dc->nbatch] = 0U;
    dc->batch_ext_cb_slot[dc->nbatch] = -1;
    ex->param_bytes = fn->param_bytes;
    if (fn->param_cbank_off != 0x160U || fn->param_bytes > 4096U) {
        gcl_rs_ext_cb0_layout cbl = { 0 };
        (void)gcl_cuda_rs_ext_cb0_layout(fn->param_cbank_off, fn->param_bytes, &cbl);
        uint32_t cboff = cbl.cboff;
        uint32_t pb = cbl.param_bytes;
        uint32_t total_cb0 = cbl.total_cb0;
        if (gcl_is_capturing(hStream)) {
            uint8_t *blob = (uint8_t *)calloc(1, total_cb0);
            if (!blob) return CUDA_ERROR_OUT_OF_MEMORY;
            gcl_cuda_rs_um_cb0_fill(blob, 0x160U, ex->block, ex->grid, 0ULL, NULL, 0U);
            gcl_cuda_rs_pack_launch_params(blob + cboff, total_cb0 - cboff, kp, fn->nparams,
                                           (const void *const *)kernelParams, (const void *const *)extra, &pb);
            gcl_auto_translate_uva_buf(ldev, fnh, blob + cboff, pb);
            ex->param_bytes = pb;
            ex->rep[0] = ex->rep[1] = ex->rep[2] = ex->rep[3] = 0ULL;
            gcl_capture_push_ext(ex, fnh, sharedMemBytes, ldev, hStream, blob, total_cb0);
            return CUDA_SUCCESS;
        }
        uint8_t *ecb = NULL;
        uint64_t eva = 0ULL;
        int eslot = gcl_ext_cb_alloc_slot(ldev, &ecb, &eva);
        if (eslot >= 0 && ecb && eva && cboff < 65536U) {
            gcl_cuda_rs_um_cb0_fill(ecb, 0x160U, ex->block, ex->grid, eva, NULL, 0U);
            if (cboff > 0x160U) memset(ecb + 0x160U, 0, cboff - 0x160U);
            memset(ecb + cboff, 0, pb);
            gcl_cuda_rs_pack_launch_params(ecb + cboff, 65536U - cboff, kp, fn->nparams,
                                           (const void *const *)kernelParams, (const void *const *)extra, &pb);
            gcl_auto_translate_uva_buf(ldev, fnh, ecb + cboff, pb);
            if (total_cb0 > cboff + pb) memset(ecb + cboff + pb, 0, total_cb0 - (cboff + pb));
            dc->batch_ext_cb_va[dc->nbatch] = eva;
            dc->batch_ext_cb_sz[dc->nbatch] = total_cb0;
            dc->batch_ext_cb_slot[dc->nbatch] = eslot;
            ex->param_bytes = pb;
        }
    } else {
        gcl_cuda_rs_pack_launch_params(ex->params, sizeof(ex->params), kp, fn->nparams,
                                       (const void *const *)kernelParams, (const void *const *)extra, &ex->param_bytes);
        gcl_auto_translate_uva_params(ldev, fnh, ex);
    }
    if (g_host_args[0]) {
        CUresult map_rc=gcl_resolve_host_args(ldev, fnh, ex);
        if (map_rc!=CUDA_SUCCESS) return map_rc;
    }
    if (gcl_is_capturing(hStream)) {
        ex->rep[0] = 0ULL;
        ex->rep[1] = 0ULL;
        ex->rep[2] = 0ULL;
        ex->rep[3] = 0ULL;
        if (ex->param_bytes < 4096U) memset(ex->params + ex->param_bytes, 0, 4096U - ex->param_bytes);
        gcl_capture_push(ex, fnh, sharedMemBytes, ldev, hStream);
        return CUDA_SUCCESS;
    }
    if ((gcl_env_flags() & GCL_ENV_INK_WATCH) && strstr(fn_name, "k_get_rows_float")) {
        static int kw_n = 0;
        if (kw_n < 8) {
            uint64_t q0=0,q1=0,q2=0; uint32_t hv[4]={0};
            if (ex->param_bytes >= 24) { memcpy(&q0, ex->params+0, 8); memcpy(&q1, ex->params+8, 8); memcpy(&q2, ex->params+16, 8); }
            if (dc->d2d_q_cnt) flush_dev_d2d_q(ldev);
            if (dc->w32_cnt) flush_dev_w32_why(ldev, 6);
            if (dc->nbatch) flush_dev_batch(ldev);
            sync_dev_hw(ldev);
            if (q1) cuMemcpyDtoH_v2(hv, (CUdeviceptr)q1, sizeof(hv));
            fprintf(stderr, "[KW %d] p0=%llx p1=%llx p2=%llx *(p1)=%08x %08x %08x %08x\n",
                    kw_n++, (unsigned long long)q0, (unsigned long long)q1, (unsigned long long)q2, hv[0], hv[1], hv[2], hv[3]);
            fflush(stderr);
        }
    }
    const gcl_rs_mod_dev_const *dc_mod = &prep->dev_const;
    dc->batch_code_va[dc->nbatch] = code_va_dev;
    dc->batch_code_bytes[dc->nbatch] = (uint32_t)fn->text_sz;
    dc->batch_cb2_va[dc->nbatch] = cb2_va_dev;
    dc->batch_cb2_sz[dc->nbatch] = (uint32_t)fn->c2_sz;
    dc->batch_cb3_va[dc->nbatch] = dc_mod->cb3_va;
    dc->batch_cb3_sz[dc->nbatch] = dc_mod->cb3_va ? (uint32_t)dc_mod->cb3_sz : 0U;
    dc->batch_cb4_va[dc->nbatch] = dc_mod->cb4_va;
    dc->batch_cb4_sz[dc->nbatch] = dc_mod->cb4_va ? (uint32_t)dc_mod->cb4_sz : 0U;
    dc->batch_stream[dc->nbatch] = hStream;
    {
        uint64_t cur_st = (uint64_t)(uintptr_t)hStream;
        int cur_nb = gcl_stream_is_nb_raw(hStream);
        if (!dc->hw_pending && dc->nbatch == 0U) dc->gr_all_nonblocking = cur_nb;
        else dc->gr_all_nonblocking = (dc->gr_all_nonblocking && cur_nb);
        if (dc->last_gr_stream != 0ULL && cur_st != dc->last_gr_stream) dc->gr_multi_stream = 1;
        dc->last_gr_stream = cur_st;
    }
    if (g_probe_device == ldev) gcl_probe_routing(ldev, fnh, ex);
    if (wf_on() && ldev != 0) gcl_trace_args(ldev, hStream, fn_name, ex);
    dc->last_kern_fn = fnh;
    {
        static int g_log_kern = -1;
        static const char *g_dump_kern = NULL;
        if (g_log_kern < 0) {
            const char *ev = getenv("GCL6_LOG_KERN");
            g_log_kern = (ev && ev[0] && ev[0] != '0') ? 1 : 0;
            g_dump_kern = getenv("GCL6_DUMP_KERN");
        }
        if (g_log_kern) {
            fprintf(stderr, "[kern] %s dev=%d g=(%u,%u,%u) b=(%u,%u,%u) sh=%u lmem=%u pb=%u regs=0x%x\n",
                    fn_name, ldev, gx, gy, gz, bx, by, bz, ex->shared_bytes, ex->lmem_bytes, ex->param_bytes, ex->regs);
            fflush(stderr);
        }
        if (g_dump_kern && g_dump_kern[0] && strstr(fn_name, g_dump_kern)) {
            fprintf(stderr, "[KDUMP] %s pb=%u lmem=%u sh=%u g=(%u,%u,%u) b=(%u,%u,%u) regs=0x%x\n",
                    fn_name, ex->param_bytes, ex->lmem_bytes, ex->shared_bytes, gx, gy, gz, bx, by, bz, ex->regs);
            for (uint32_t o = 0; o + 8 <= ex->param_bytes && o < 512; o += 8) {
                uint64_t q = 0; uint64_t boff = 0;
                memcpy(&q, ex->params + o, 8);
                int is_ptr = (q >= 0x1000000000ULL && q < 0x10000000000ULL);
                gcl_drv_buf *mb = is_ptr ? find_buf_dev(q, ldev, &boff) : NULL;
                void *uh = (is_ptr && !mb) ? find_uva_host_ptr((CUdeviceptr)q) : NULL;
                fprintf(stderr, "  +%03u: 0x%016llx%s", o, (unsigned long long)q,
                        is_ptr ? (mb ? " [MAPPED]" : (uh ? " [UVA]" : " [UNMAPPED!]")) : "");
                if (mb) fprintf(stderr, "(base=%llx len=%llx off=%llx)", (unsigned long long)mb->va, (unsigned long long)mb->len, (unsigned long long)boff);
                if (uh) fprintf(stderr, "(host=%p)", uh);
                if (is_ptr && !mb && !uh) {
                    MEMORY_BASIC_INFORMATION mbi;
                    if (VirtualQuery((LPCVOID)(uintptr_t)q, &mbi, sizeof(mbi)) == sizeof(mbi)) {
                        fprintf(stderr, "(vq base=%p alloc=%p sz=%llx st=%lx prot=%lx type=%lx)",
                                mbi.BaseAddress, mbi.AllocationBase, (unsigned long long)mbi.RegionSize,
                                (unsigned long)mbi.State, (unsigned long)mbi.Protect, (unsigned long)mbi.Type);
                    }
                }
                fprintf(stderr, "\n");
            }
            fflush(stderr);
        }
    }
    dc->nbatch++;
    InterlockedIncrement(&g_any_batch);
    if (dc->batch_ext_cb_va[dc->nbatch - 1U] != 0ULL) {
        if (flush_dev_batch(ldev) != 0) return (CUresult)719;
        return CUDA_SUCCESS;
    }
    NLOG("[nvcuda] cuLaunchKernel(%s, dev=%d, %u,%u,%u, %u,%u,%u) queued=%u\n",
         fn_name, ldev, gx, gy, gz, bx, by, bz, dc->nbatch);
    /* Diagnostic only. Sample the completion of individual launches on
     * the selected peer, without resetting a live channel on a slow poll. */
    if (g_probe_device == ldev) {
        CUresult submitted = flush_dev_batch(ldev);
        if (submitted) return submitted;
        const uint32_t target = dc->pending_tag;
        ULONGLONG start = GetTickCount64();
        CUresult status;
        do {
            status = gcl_query_hw_pending_locked(ldev);
            if (status != CUDA_ERROR_NOT_READY) break;
            _mm_pause();
        } while (GetTickCount64()-start < 250);
        fprintf(stderr,"[fence] gpu=%d tag=%u status=%d ms=%llu kernel=%s\n",
                ldev,target,(int)status,(unsigned long long)(GetTickCount64()-start),fn_name);
        fflush(stderr);
        /* NOT_READY remains pending for the normal stream query/sync. */
        return status == CUDA_ERROR_NOT_READY ? CUDA_SUCCESS : status;
    }

    {
        static int g_kprof = -1;
        if (g_kprof < 0) g_kprof = getenv("GCL6_KPROF") ? 1 : 0;
        if (g_kprof) {
            LARGE_INTEGER f0, t0, t1;
            QueryPerformanceFrequency(&f0);
            QueryPerformanceCounter(&t0);
            CUresult kr = flush_dev_batch(ldev);
            if (kr == CUDA_SUCCESS) kr = sync_dev_hw(ldev);
            QueryPerformanceCounter(&t1);
            double ms = (double)(t1.QuadPart - t0.QuadPart) * 1000.0 / (double)f0.QuadPart;
            if (ms >= 2.0 || kr != CUDA_SUCCESS) {
                fprintf(stderr, "[kprof] %.2f ms rc=%d %s g=(%u,%u,%u) b=(%u,%u,%u) smem=%u+%u regs=%u lmem=%u bar=%u\n",
                        ms, (int)kr, fn_name, gx, gy, gz, bx, by, bz, fn->shmem, sharedMemBytes, fn->regs, fn->lmem, fn->barriers);
                fflush(stderr);
            }
            return kr;
        }
    }
    {
        static uint32_t g_cap = 0;
        if (!g_cap) {
            const char *ev = getenv("GCL6_BATCH_CAP");
            g_cap = ev ? (uint32_t)atoi(ev) : (GCL_MAX_BATCH / 2U);
            if (!g_cap || g_cap > GCL_MAX_BATCH) g_cap = GCL_MAX_BATCH / 2U;
        }
        if (dc->nbatch >= g_cap) {
            return flush_dev_batch(ldev);
        }
    }
    return CUDA_SUCCESS;
}

static CUresult cuLaunchKernel_impl(CUfunction f, unsigned int gx, unsigned int gy, unsigned int gz, unsigned int bx, unsigned int by, unsigned int bz, unsigned int sharedMemBytes, CUstream hStream, void **kernelParams, void **extra);
DLLEXPORT CUresult cuLaunchKernel(
    CUfunction f, unsigned int gx, unsigned int gy, unsigned int gz,
    unsigned int bx, unsigned int by, unsigned int bz,
    unsigned int sharedMemBytes, CUstream hStream, void **kernelParams, void **extra) {
    gcl_prof_inc(GCL_PROF_KERNEL_LAUNCHES);
    if (!qpc_prof_on()) return cuLaunchKernel_impl(f, gx, gy, gz, bx, by, bz, sharedMemBytes, hStream, kernelParams, extra);
    LONG64 t0 = qp_now();
    CUresult r = cuLaunchKernel_impl(f, gx, gy, gz, bx, by, bz, sharedMemBytes, hStream, kernelParams, extra);
    LONG64 _lkc = InterlockedIncrement64(&g_qp_lk_cnt);
    InterlockedAdd64(&g_qp_lk_ticks, qp_now() - t0);
    if ((_lkc % 500) == 0) gcl_qpc_prof_dump();
    return r;
}
static CUresult cuLaunchKernel_impl(
    CUfunction f, unsigned int gx, unsigned int gy, unsigned int gz,
    unsigned int bx, unsigned int by, unsigned int bz,
    unsigned int sharedMemBytes, CUstream hStream, void **kernelParams, void **extra) {
    (void)hStream;
    if (!f) return CUDA_ERROR_INVALID_VALUE;
    uint64_t fh = (uint64_t)(uintptr_t)f;
    int req_dev = (g_cur_dev >= 0 && g_cur_dev < g_ndevs) ? g_cur_dev : -1;
    gcl_rs_func_launch_prep prep;
    gcl_kparam kp[256];
    CUresult frc = (CUresult)gcl_cuda_rs_mod_func_launch_prep(fh, req_dev, &prep, kp, 256U);
    if (frc != CUDA_SUCCESS) return frc;
    const char *fn_name = prep.name_ptr ? (const char *)(uintptr_t)prep.name_ptr : "?";
    { static int g_lc = 0; if (g_lc < 15) { g_lc++; MLOG("[ms] launch#%d %s g=%u,%u,%u b=%u,%u,%u sh=%u\n", g_lc, fn_name, gx, gy, gz, bx, by, bz, sharedMemBytes ? sharedMemBytes : prep.info.shmem); } }
    ALOG("[after] cuLaunchKernel(%s, %u,%u,%u, %u,%u,%u)\n", fn_name, gx, gy, gz, bx, by, bz);
    int ldev = prep.resolved_dev;
    int dev_clamped = 0;
    if (ldev < 0 || ldev >= g_ndevs) { ldev = 0; dev_clamped = 1; }
    {
        gcl_rs_launch_dims ldims = {
            gx, gy, gz, bx, by, bz, sharedMemBytes, prep.info.shmem,
            0U, 0U, 0U,
            g_devs[ldev].cc_major, g_devs[ldev].cc_minor,
            (g_devs[ldev].max_smem_per_sm > 0) ? (uint32_t)g_devs[ldev].max_smem_per_sm : 0U,
            0U, 0U
        };
        CUresult vrc = (CUresult)gcl_cuda_rs_validate_launch_dims(&ldims);
        if (vrc != CUDA_SUCCESS) return vrc;
    }
    if (g_devs[ldev].sticky_err) return (CUresult)g_devs[ldev].sticky_err;
    int need_load = dev_clamped || (prep.prog_id_dev == 0U) || prep.needs_cb34 ||
                    (prep.dev_const.cb3_ptr && !prep.dev_const.cb3_va && g_last_cb3_mod[ldev] != prep.info.mod_handle) ||
                    (prep.dev_const.cb4_ptr && !prep.dev_const.cb4_va && g_last_cb4_mod[ldev] != prep.info.mod_handle);
    if (need_load) {
        CUresult lrc = ensure_prog_loaded_dev(f, ldev);
        if (lrc != CUDA_SUCCESS) return lrc;
        frc = (CUresult)gcl_cuda_rs_mod_func_launch_prep(fh, ldev, &prep, NULL, 0U);
        if (frc != CUDA_SUCCESS) return frc;
    }
    gcl_drv_dev *dc = &g_devs[ldev];
    CRITICAL_SECTION *cs = dc->dev_cs_init ? &dc->dev_cs : &g_um_cs;
    EnterCriticalSection(cs);
    CUresult rc = gcl_enqueue_kernel_locked(dc, ldev, f, &prep, kp, fn_name, gx, gy, gz, bx, by, bz,
                                            sharedMemBytes, hStream, kernelParams, extra);
    LeaveCriticalSection(cs);
    return rc;
}

/* ===== Streams / Events / Peer / Errors ===== */
static volatile LONG g_stream_hp_pool[256] = { 0 };
static volatile LONG g_stream_wr_pool[256] = { 0 };
static unsigned long long g_stream_id_slots[1024] = { 0 };
static int gcl_is_stream(CUstream h) {
    return gcl_cuda_rs_stream_is_valid((uint64_t)(uintptr_t)h);
}
static int gcl_stream_dev(CUstream st) {
    return gcl_cuda_rs_stream_dev_or_default((uint64_t)(uintptr_t)st, g_cur_dev);
}
static void gcl_stream_mark_gr(CUstream h, uint64_t epoch, uint32_t tag) {
    (void)gcl_cuda_rs_stream_mark_gr((uint64_t)(uintptr_t)h, epoch, tag);
}
static int gcl_stream_gr_done(gcl_drv_dev *dc, CUstream h) {
    if (!dc || !dc->um_ready || !dc->um.sem_va) return 0;
    gcl_rs_stream_info si;
    if (gcl_cuda_rs_stream_get_info((uint64_t)(uintptr_t)h, &si) != CUDA_SUCCESS) return 0;
    if ((si.flags & 1U) == 0U) return 0;
    volatile uint32_t *sem = (volatile uint32_t *)(uintptr_t)dc->um.sem_va;
    return (si.last_tag_epoch != dc->um_epoch) || (si.last_gr_tag == 0U) || ((int32_t)(*sem - si.last_gr_tag) >= 0);
}
DLLEXPORT CUresult cuStreamCreateWithPriority(CUstream *phStream, unsigned int flags, int priority);
DLLEXPORT CUresult cuStreamCreate(CUstream *phStream, unsigned int Flags) {
    return cuStreamCreateWithPriority(phStream, Flags, 0);
}
DLLEXPORT CUresult cuStreamDestroy_v2(CUstream hStream) {
    uint64_t sh = (uint64_t)(uintptr_t)hStream;
    gcl_rs_stream_info si;
    if (gcl_cuda_rs_stream_begin_destroy(sh, &si)) {
        gcl_wait_host_pending(&g_stream_hp_pool[si.hp_pool_idx & 255U]);
        gcl_wait_host_pending(&g_stream_wr_pool[si.wr_pool_idx & 255U]);
        if (si.wait_host_pending) {
            gcl_wait_host_pending((volatile LONG *)(uintptr_t)si.wait_host_pending);
        }
        if (si.slot_idx < 1024U) g_stream_id_slots[si.slot_idx] = 0ULL;
        (void)gcl_cuda_rs_stream_finish_destroy(sh);
    }
    return CUDA_SUCCESS;
}
static volatile LONG64 g_gp_last_end = 0;
static volatile LONG64 g_gp_qcalls = 0;
static volatile LONG64 g_gp_sync_ms = 0;
static volatile LONG64 g_gp_h2d_calls = 0;
static volatile LONG64 g_gp_d2h_calls = 0;
static CUresult gcl_query_hw_pending_locked(int dev) {
    if (dev < 0 || dev >= g_ndevs) return CUDA_SUCCESS;
    gcl_drv_dev *dc = &g_devs[dev];
    if (dc->sticky_err) return (CUresult)dc->sticky_err;
    if (!dc->hw_pending) return CUDA_SUCCESS;
    InterlockedIncrement64(&g_gp_qcalls);
    if (dc->um_ready && dc->pending_tag) {
        volatile uint32_t *sem = (volatile uint32_t *)(uintptr_t)dc->um.sem_va;
        volatile uint32_t *um_state = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
        volatile uint32_t *ce2_sem = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x380);
        uint32_t ce2_t = um_state[17];
        if ((int32_t)(*sem - dc->pending_tag) >= 0 && (ce2_t == 0U || (int32_t)(*ce2_sem - ce2_t) >= 0)) {
            dc->hw_pending = 0;
            dc->pending_tag = 0;
            dc->d2h_first = dc->d2h_end = 0;
            return CUDA_SUCCESS;
        }
        return CUDA_ERROR_NOT_READY;
    }
    uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_HW_STATUS, 0, 0, 0, 0, 0, 0 }, rep[8] = { 0 };
    GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
    DWORD r2 = 0;
    if (!gcl_ioctl(dc->h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &r2, NULL) ||
        !(rep[2] & 1ULL)) return CUDA_ERROR_UNKNOWN;
    if (rep[2] & 2ULL) return CUDA_ERROR_NOT_READY;
    dc->hw_pending = 0;
    dc->pending_tag = 0;
    dc->d2h_first = dc->d2h_end = 0;
    return CUDA_SUCCESS;
}
static CUresult gcl_query_hw_pending(int dev) {
    if (dev < 0 || dev >= g_ndevs) return CUDA_SUCCESS;
    gcl_drv_dev *dc = &g_devs[dev];
    if (dc->sticky_err) return (CUresult)dc->sticky_err;
    CRITICAL_SECTION *cs = dc->dev_cs_init ? &dc->dev_cs : (g_cs_init ? &g_um_cs : NULL);
    if (cs) EnterCriticalSection(cs);
    CUresult rc = gcl_query_hw_pending_locked(dev);
    if (cs) LeaveCriticalSection(cs);
    return rc;
}
/* Both submission and completion must be serialized with the owner.
 * Sampling hw_pending without its lock can miss a concurrent DMA submit. */
static CUresult gcl_wait_owner(int dev) {
    if (dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_DEVICE;
    gcl_drv_dev *dc=&g_devs[dev];
    CRITICAL_SECTION *cs=dc->dev_cs_init ? &dc->dev_cs : (g_cs_init ? &g_um_cs : NULL);
    if (cs) EnterCriticalSection(cs);
    CUresult rc=flush_dev_batch(dev);
    if (rc==CUDA_SUCCESS && dc->hw_pending) {
        ULONGLONG t0=GetTickCount64();
        rc=sync_dev_hw(dev);
        InterlockedAdd64(&g_gp_sync_ms,(LONG64)(GetTickCount64()-t0));
    }
    if (rc==CUDA_SUCCESS) dc->d2h_first=dc->d2h_end=0;
    if (cs) LeaveCriticalSection(cs);
    return rc;
}
DLLEXPORT CUresult cuStreamSynchronize(CUstream hStream) {
    g_sync_why = "stream_sync";
    uint64_t sh = (uint64_t)(uintptr_t)hStream;
    gcl_rs_stream_info si;
    int valid_s = (gcl_cuda_rs_stream_get_info(sh, &si) == CUDA_SUCCESS);
    int dev = valid_s ? si.dev : g_cur_dev;
    if (dev>=0 && dev<g_ndevs && g_devs[dev].sticky_err) return (CUresult)g_devs[dev].sticky_err;
    if (dev>=0 && dev<g_ndevs && hStream && g_devs[dev].dev_cs_init) {
        gcl_drv_dev *dc=&g_devs[dev];
        EnterCriticalSection(&dc->dev_cs);
        if (valid_s && (si.flags & 1U) && dc->um_ready && dc->um.sem_va) {
            int has_queued = 0;
            for (uint32_t i = 0; i < dc->nbatch; i++) {
                if (dc->batch_stream[i] == hStream) { has_queued = 1; break; }
            }
            volatile uint32_t *sem = (volatile uint32_t *)(uintptr_t)dc->um.sem_va;
            int gr_done = (si.last_tag_epoch != dc->um_epoch) ||
                          (si.last_gr_tag == 0U) ||
                          ((int32_t)(*sem - si.last_gr_tag) >= 0);
            if (!has_queued && !dc->d2d_q_cnt && !dc->w32_cnt && gr_done) {
                volatile uint32_t *state = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
                uint32_t tail = state[17];
                CUresult r = gcl_wait_ce2_tag(dc, tail);
                LeaveCriticalSection(&dc->dev_cs);
                gcl_wait_host_pending(&g_stream_hp_pool[si.hp_pool_idx & 255U]);
                gcl_wait_host_pending(&g_stream_wr_pool[si.wr_pool_idx & 255U]);
                if (si.wait_host_pending) {
                    gcl_wait_host_pending((volatile LONG *)(uintptr_t)si.wait_host_pending);
                    (void)gcl_cuda_rs_stream_set_wait_pending(sh, 0ULL);
                }
                return r;
            }
        }
        if (dc->ce_upload_stream==(uint64_t)(uintptr_t)hStream &&
            gcl_independent_graph(dc,hStream)) {
            /* A later upload can share this CE queue. Include the current
             * tail, but keep the pending GR fence intact. */
            volatile uint32_t *state=(volatile uint32_t *)(uintptr_t)(dc->um.sem_va+0x100);
            uint32_t tail=state[17];
            uint32_t tag=dc->ce_upload_tag;
            if (tail && (int32_t)(tail-tag)>0) tag=tail;
            CUresult r=gcl_wait_ce2_tag(dc,tag);
            LeaveCriticalSection(&dc->dev_cs);
            return r;
        }
        LeaveCriticalSection(&dc->dev_cs);
    }
    CUresult sync_rc = gcl_wait_owner(dev);
    if (valid_s) {
        gcl_wait_host_pending(&g_stream_hp_pool[si.hp_pool_idx & 255U]);
        gcl_wait_host_pending(&g_stream_wr_pool[si.wr_pool_idx & 255U]);
        if (si.wait_host_pending) {
            gcl_wait_host_pending((volatile LONG *)(uintptr_t)si.wait_host_pending);
            (void)gcl_cuda_rs_stream_set_wait_pending(sh, 0ULL);
        }
    } else {
        gcl_wait_host_pending(&g_default_host_pending);
    }
    return sync_rc;
}
DLLEXPORT CUresult cuStreamQuery(CUstream hStream) {
    uint64_t sh = (uint64_t)(uintptr_t)hStream;
    gcl_rs_stream_info si;
    int valid_s = (gcl_cuda_rs_stream_get_info(sh, &si) == CUDA_SUCCESS);
    int dev = valid_s ? si.dev : g_cur_dev;
    if (dev >= 0 && dev < g_ndevs && g_devs[dev].sticky_err) return (CUresult)g_devs[dev].sticky_err;
    if (valid_s) {
        if (InterlockedCompareExchange(&g_stream_hp_pool[si.hp_pool_idx & 255U], 0, 0) > 0) return CUDA_ERROR_NOT_READY;
        if (InterlockedCompareExchange(&g_stream_wr_pool[si.wr_pool_idx & 255U], 0, 0) > 0) return CUDA_ERROR_NOT_READY;
        if (si.wait_host_pending) {
            if (InterlockedCompareExchange((volatile LONG *)(uintptr_t)si.wait_host_pending, 0, 0) > 0) return CUDA_ERROR_NOT_READY;
            (void)gcl_cuda_rs_stream_set_wait_pending(sh, 0ULL);
        }
    } else {
        if (InterlockedCompareExchange(&g_default_host_pending, 0, 0) > 0) return CUDA_ERROR_NOT_READY;
    }
    if (dev >= 0 && dev < g_ndevs) {
        gcl_drv_dev *dc = &g_devs[dev];
        if (!dc->nbatch && !dc->d2d_q_cnt && !dc->w32_cnt) {
            if (!dc->hw_pending) return CUDA_SUCCESS;
            if (dc->um_ready && dc->um.sem_va && dc->pending_tag) {
                volatile uint32_t *sem = (volatile uint32_t *)(uintptr_t)dc->um.sem_va;
                volatile uint32_t *um_state = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
                volatile uint32_t *ce2_sem = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x380);
                uint32_t target = dc->pending_tag;
                uint32_t ce2_t = um_state[17];
                if ((int32_t)(*sem - target) < 0 || (ce2_t != 0U && (int32_t)(*ce2_sem - ce2_t) < 0))
                    return CUDA_ERROR_NOT_READY;
            }
        }
    }
    CUresult r = flush_dev_batch(dev);
    if (r != CUDA_SUCCESS) return r;
    return gcl_query_hw_pending(dev);
}
DLLEXPORT CUresult cuEventCreate(CUevent *phEvent, unsigned int Flags) {
    if (!phEvent) return CUDA_ERROR_INVALID_VALUE;
    CUresult vrc = (CUresult)gcl_cuda_rs_event_validate_create(Flags);
    if (vrc != CUDA_SUCCESS) return vrc;
    gcl_drv_event *ev = (gcl_drv_event *)calloc(1, sizeof(gcl_drv_event));
    if (!ev) return CUDA_ERROR_OUT_OF_MEMORY;
    ev->flags = Flags;
    ev->dev = g_cur_dev;
    *phEvent = ev;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuEventDestroy_v2(CUevent hEvent) { if (hEvent) { gcl_drv_event *ev = (gcl_drv_event *)hEvent; if (ev->ipc_ev) CloseHandle(ev->ipc_ev); free(ev); } return CUDA_SUCCESS; }
static CUresult cuEventRecord_impl(CUevent hEvent, CUstream hStream, unsigned int flags) {
    if (!hEvent) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_event *ev = (gcl_drv_event *)hEvent;
    int dev = gcl_stream_dev(hStream);
    if (ev->dev != dev) return CUDA_ERROR_INVALID_HANDLE;
    if (dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_CONTEXT;
    if (gcl_is_capturing(hStream)) {
        if (flags & 1U) {
            /* CU_EVENT_RECORD_EXTERNAL: emit a real graph EVENT_RECORD node (kind=9)
               so replay records the fence for host/external stream synchronization. */
            uint32_t idx = 0;
            if (!gcl_capture_push_ext_event(9, hEvent, dev, hStream, &idx))
                return CUDA_ERROR_OUT_OF_MEMORY;
            ev->capture_id = g_capture_id;
            ev->cap_node_plus1 = (int32_t)idx + 1;
            g_cap_ev_rec++;
            return CUDA_SUCCESS;
        }
        uint8_t si = gcl_cap_track_stream(hStream);
        int32_t last = g_cap_stream_last[si];
        if (g_cap_stream_xdep[si] > last) last = g_cap_stream_xdep[si];
        ev->capture_id = g_capture_id;
        ev->cap_node_plus1 = (last >= 0) ? (last + 1) : 0;
        g_cap_ev_rec++;
        return CUDA_SUCCESS;
    }
    gcl_drv_dev *dc = &g_devs[dev];
    if (dc->sticky_err) return (CUresult)dc->sticky_err;
    if ((ev->flags & 2U) && !(ev->flags & 4U) && !ev->ipc_ev && dc->um_ready) {
        (void)gcl_ensure_um_ext_ring(dev);
        (void)gcl_ensure_peer_sem(dev);
    }
    CRITICAL_SECTION *cs = dc->dev_cs_init ? &dc->dev_cs : (g_cs_init ? &g_um_cs : NULL);
    if (cs) EnterCriticalSection(cs);
    CUresult rc = flush_dev_batch(dev);
    /* IPC publication must be safe even if the handle is exported after
       recording. Without an observable fence finish the producer here. */
    if (rc == CUDA_SUCCESS && (!(ev->flags & 2U) || (ev->flags & 4U) ||
        (dc->hw_pending && (!dc->um_ready || !dc->pending_tag))))
        rc = sync_dev_hw(dev);
    if (rc == CUDA_SUCCESS) {
        ev->peer_sem_valid = 0;
        ev->peer_sem_seq = 0U;
        int hw_still_busy = dc->hw_pending;
        if (hw_still_busy && dc->um_ready && dc->pending_tag && dc->um.sem_va) {
            volatile uint32_t *sem = (volatile uint32_t *)(uintptr_t)dc->um.sem_va;
            volatile uint32_t *u = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
            uint32_t ce_t = u[17];
            if ((int32_t)(*sem - dc->pending_tag) >= 0 &&
                (!ce_t || (int32_t)(sem[0x380 / 4] - ce_t) >= 0)) {
                MemoryBarrier();
                hw_still_busy = 0;
            }
        }
        if ((ev->flags & 2U) && !(ev->flags & 4U) && !ev->ipc_ev &&
            hw_still_busy && dc->um_ready && dc->um_ext_cpu && g_peer_sem_va[dev]) {
            uint32_t seq = ++dc->peer_ev_seq;
            if (seq == 0U) {
                (void)sync_dev_hw(dev);
                if (g_peer_sem_cpu) g_peer_sem_cpu[dev * 16] = 0U;
                seq = ++dc->peer_ev_seq;
            }
            if (dc->hw_pending) {
                uint64_t pva = g_peer_sem_va[dev] + (uint64_t)dev * 64ULL;
                if (gcl_um_emit_peer_sem_locked(dev, pva, seq, 0x00100001U, 0)) {
                    ev->peer_sem_seq = seq;
                    ev->peer_sem_valid = 1;
                }
            }
        }
        /* Snapshot the producer's fences. Later work on this device must
           not make an already completed generation pending again. */
        ++ev->generation;
        ev->um_epoch = dc->um_epoch;
        ev->complete = !hw_still_busy;
        ev->gr_tag = ev->ce_tag = 0;
        if (hw_still_busy && dc->um_ready && dc->pending_tag) {
            volatile uint32_t *u = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
            ev->gr_tag = dc->pending_tag;
            ev->ce_tag = u[17];
        }
        ev->capture_id = 0;
        ev->stream = (uint64_t)(uintptr_t)hStream;
        ev->host_pending_ptr = NULL;
        {
            gcl_rs_stream_info si;
            if (gcl_cuda_rs_stream_get_info((uint64_t)(uintptr_t)hStream, &si) == CUDA_SUCCESS) {
                volatile LONG *hp = &g_stream_hp_pool[si.hp_pool_idx & 255U];
                if (InterlockedCompareExchange(hp, 0, 0) > 0) {
                    ev->host_pending_ptr = hp;
                    ev->complete = 0;
                } else if (si.wait_host_pending &&
                           InterlockedCompareExchange((volatile LONG *)(uintptr_t)si.wait_host_pending, 0, 0) > 0) {
                    ev->host_pending_ptr = (volatile LONG *)(uintptr_t)si.wait_host_pending;
                    ev->complete = 0;
                }
            }
        }
        if (!(ev->flags & 2U)) QueryPerformanceCounter(&ev->ts);
        ev->recorded = 1;
        if (ev->ipc_ev) SetEvent(ev->ipc_ev);
    }
    if (cs) LeaveCriticalSection(cs);
    return rc;
}
DLLEXPORT CUresult cuEventRecord(CUevent hEvent, CUstream hStream) {
    return cuEventRecord_impl(hEvent, hStream, 0U);
}
/* Inspect only the recorded work, never clear pending state for a later
   submission. Unmapped and untagged work keeps the device fallback. */
static CUresult gcl_event_status(gcl_drv_event *ev, int wait) {
    int dev = ev->dev;
    if (dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_CONTEXT;
    gcl_drv_dev *dc = &g_devs[dev];
    if (dc->sticky_err) return (CUresult)dc->sticky_err;
    /* Lock-free fast path for high-frequency cuEventQuery / already-complete cuEventSynchronize. */
    if (!ev->host_pending_ptr) {
        if (!ev->recorded || ev->complete) return CUDA_SUCCESS;
        if (!wait) {
            uint32_t gr = ev->gr_tag, ce = ev->ce_tag;
            uint64_t epoch = ev->um_epoch;
            if (gr && dc->um_ready && dc->um_epoch == epoch && dc->um.sem_va) {
                volatile uint32_t *sem = (volatile uint32_t *)(uintptr_t)dc->um.sem_va;
                if ((int32_t)(*sem - gr) < 0 || (ce && (int32_t)(sem[0x380/4] - ce) < 0))
                    return CUDA_ERROR_NOT_READY;
                MemoryBarrier();
                ev->complete = 1;
                return CUDA_SUCCESS;
            }
        }
    }
    CRITICAL_SECTION *cs = dc->dev_cs_init ? &dc->dev_cs : (g_cs_init ? &g_um_cs : NULL);
    if (cs) EnterCriticalSection(cs);
    if (ev->host_pending_ptr) {
        volatile LONG *hp = ev->host_pending_ptr;
        if (InterlockedCompareExchange(hp, 0, 0) > 0) {
            if (!wait) {
                if (cs) LeaveCriticalSection(cs);
                return CUDA_ERROR_NOT_READY;
            }
            if (cs) LeaveCriticalSection(cs);
            gcl_wait_host_pending(hp);
            if (cs) EnterCriticalSection(cs);
        }
        ev->host_pending_ptr = NULL;
        if (!ev->gr_tag) ev->complete = 1;
    }
    if (!ev->recorded || ev->complete) {
        if (cs) LeaveCriticalSection(cs);
        return CUDA_SUCCESS;
    }
    const uint64_t generation = ev->generation;
    const uint32_t gr = ev->gr_tag, ce = ev->ce_tag;
    const uint64_t epoch = ev->um_epoch;
    if (cs) LeaveCriticalSection(cs);
    if (!cs || !gr) return CUDA_ERROR_UNKNOWN;
    ULONGLONG start = 0ULL;
    LONGLONG q_start = 0;
    int past_spin_budget = 0;
    unsigned spins = 0;
    for (;;) {
        if (dc->um_ready && dc->um_epoch == epoch && dc->um.sem_va) {
            volatile uint32_t *sem = (volatile uint32_t *)(uintptr_t)dc->um.sem_va;
            if ((int32_t)(*sem - gr) >= 0 &&
                (!ce || (int32_t)(sem[0x380/4] - ce) >= 0)) {
                MemoryBarrier();
                if (InterlockedCompareExchange64((volatile LONG64 *)&ev->generation, (LONG64)generation, (LONG64)generation) == (LONG64)generation) {
                    InterlockedExchange(&ev->complete, 1);
                }
                return CUDA_SUCCESS;
            }
            if (!wait) return CUDA_ERROR_NOT_READY;
            if ((++spins & 1023U) == 0U) {
                if (!past_spin_budget) {
                    LONGLONG budget = gcl_um_spin_budget_ticks();
                    LARGE_INTEGER qn;
                    QueryPerformanceCounter(&qn);
                    if (!q_start) {
                        q_start = qn.QuadPart;
                    } else if (qn.QuadPart - q_start >= budget || spins >= 65536U) {
                        past_spin_budget = 1;
                    }
                }
                if (past_spin_budget && (spins & 4095U) == 0U) {
                    ULONGLONG now = GetTickCount64();
                    if (!start) start = now;
                    else if (now - start >= 5000ULL) return 719;
                    SwitchToThread();
                }
            }
            _mm_pause();
            continue;
        }
        EnterCriticalSection(cs);
        if (!dc->um_ready || dc->um_epoch != epoch || !dc->um.sem_va) {
            LeaveCriticalSection(cs);
            return 719; /* (CUresult)719 */
        }
        LeaveCriticalSection(cs);
    }
}
DLLEXPORT CUresult cuEventSynchronize(CUevent hEvent) {
    if (!hEvent) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_event *ev = (gcl_drv_event *)hEvent;
    if (ev->ipc_ev) {
        DWORD w = WaitForSingleObject(ev->ipc_ev,5000);
        if (w!=WAIT_OBJECT_0) return w==WAIT_TIMEOUT ? CUDA_ERROR_NOT_READY : CUDA_ERROR_UNKNOWN;
        return CUDA_SUCCESS;
    }
    g_qp_sync_bkt = QP_SYNC_EVENT;
    return gcl_event_status(ev,1);
}
DLLEXPORT CUresult cuEventQuery(CUevent hEvent) {
    if (!hEvent) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_event *ev = (gcl_drv_event *)hEvent;
    if (ev->ipc_ev) {
        DWORD w = WaitForSingleObject(ev->ipc_ev,0);
        return w==WAIT_OBJECT_0 ? CUDA_SUCCESS : (w==WAIT_TIMEOUT ? CUDA_ERROR_NOT_READY : CUDA_ERROR_UNKNOWN);
    }
    return gcl_event_status(ev,0);
}
DLLEXPORT CUresult cuEventElapsedTime(float *pMilliseconds, CUevent hStart, CUevent hEnd) {
    if (!pMilliseconds || !hStart || !hEnd) return CUDA_ERROR_INVALID_VALUE;
    const gcl_drv_event *a = (const gcl_drv_event *)hStart, *b = (const gcl_drv_event *)hEnd;
    if (!g_qpc_freq.QuadPart) QueryPerformanceFrequency(&g_qpc_freq);
    return (CUresult)gcl_cuda_rs_ctx_event_elapsed_ms(
        (uint64_t)a->ts.QuadPart, (uint64_t)b->ts.QuadPart, (uint64_t)g_qpc_freq.QuadPart,
        a->dev, b->dev, a->recorded, b->recorded, a->complete, b->complete, a->flags, b->flags, pMilliseconds);
}
static int32_t gcl_peer_env_override(void) {
    const char *no_peer = getenv("GCL6_NO_PEER_ACCESS");
    if (no_peer && no_peer[0] && no_peer[0] != '0') return 0;
    const char *en_peer = getenv("GCL6_ENABLE_PEER_ACCESS");
    if (!en_peer || !en_peer[0]) return -1;
    return (en_peer[0] == '0') ? 0 : 1;
}
DLLEXPORT CUresult cuDeviceCanAccessPeer(int *canAccessPeer, CUdevice dev, CUdevice peerDev) {
    if (!canAccessPeer || dev < 0 || dev >= g_ndevs || peerDev < 0 || peerDev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    if (dev != peerDev && g_devs[peerDev].bar1_pa != 0ULL) {
        gcl_ensure_bar1_win(peerDev);
    }
    gcl_rs_peer_caps_in inp = {
        dev, peerDev, g_devs[peerDev].bar1_pa,
        g_devs[peerDev].bar1_mapped_base, g_devs[peerDev].bar1_mapped_bytes,
        gcl_peer_env_override()
    };
    int can = gcl_cuda_rs_peer_can_access(&inp);
    if (can && g_devs[dev].boot0 && g_devs[peerDev].boot0) {
        if (!gcl_cuda_rs_peer_p2p_supported(g_devs[dev].boot0) ||
            !gcl_cuda_rs_peer_p2p_supported(g_devs[peerDev].boot0)) {
            can = 0;
        }
    }
    *canAccessPeer = can;
    gcl_nvcuda_redir_log("cuDeviceCanAccessPeer(dev=%d, peer=%d) -> rc=0 can=%d", dev, peerDev, can);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxEnablePeerAccess(CUcontext peerCtx, unsigned int Flags) {
    int peer_dev = ctx_to_dev(peerCtx);
    int cur_dev = g_cur_dev;
    if (!peerCtx || Flags || peer_dev < 0 || peer_dev >= g_ndevs || peer_dev == cur_dev) return CUDA_ERROR_INVALID_VALUE;
    gcl_ensure_bar1_win(peer_dev);
    gcl_rs_peer_caps_in inp = {
        cur_dev, peer_dev, g_devs[peer_dev].bar1_pa,
        g_devs[peer_dev].bar1_mapped_base, g_devs[peer_dev].bar1_mapped_bytes,
        gcl_peer_env_override()
    };
    if (!gcl_cuda_rs_peer_can_access(&inp)) return (CUresult)217; /* CUDA_ERROR_PEER_ACCESS_UNSUPPORTED */
    if (g_devs[cur_dev].boot0 && g_devs[peer_dev].boot0 &&
        (!gcl_cuda_rs_peer_p2p_supported(g_devs[cur_dev].boot0) ||
         !gcl_cuda_rs_peer_p2p_supported(g_devs[peer_dev].boot0))) {
        return (CUresult)217;
    }
    if (g_devs[cur_dev].peer_enabled_mask & (1ULL << peer_dev)) {
        g_devs[cur_dev].peer_prefer_bar1 = 1;
        g_devs[peer_dev].peer_prefer_bar1 = 1;
        return (CUresult)704; /* CUDA_ERROR_PEER_ACCESS_ALREADY_ENABLED */
    }
    g_devs[cur_dev].peer_enabled_mask |= (1ULL << peer_dev);
    g_devs[cur_dev].peer_prefer_bar1 = 1;
    g_devs[peer_dev].peer_prefer_bar1 = 1;
    int imported = 0;
    for (int i = 0; i < GCL_MAX_BUFS; i++) {
        uint64_t bva = 0, bpa = 0;
        size_t blen = 0;
        EnterCriticalSection(&g_cs);
        if (g_bufs[i].used && g_bufs[i].dev == peer_dev && !g_bufs[i].is_vmm && g_bufs[i].vram_pa && g_bufs[i].va) {
            bva = g_bufs[i].va; bpa = g_bufs[i].vram_pa; blen = g_bufs[i].len;
        }
        LeaveCriticalSection(&g_cs);
        if (bva && gcl_peer_import_one(peer_dev, cur_dev, bva, bpa, blen, 1)) {
            EnterCriticalSection(&g_cs);
            if (g_bufs[i].used && g_bufs[i].va == bva && !(g_bufs[i].peer_mapped_mask & (1ULL << cur_dev))) {
                g_bufs[i].peer_mapped_mask |= (1ULL << cur_dev);
                InterlockedIncrement(&g_devs[peer_dev].peer_imported_count);
            }
            LeaveCriticalSection(&g_cs);
            imported++;
        }
    }
    if (imported > 0) {
        gcl_peer_flush_tlb(cur_dev);
    }
    NLOG("[nvcuda] PeerAccess dev%d -> dev%d ENABLED (imported %d BAR1-visible bufs)\n", cur_dev, peer_dev, imported);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxDisablePeerAccess(CUcontext peerCtx) {
    int peer_dev = ctx_to_dev(peerCtx);
    int cur_dev = g_cur_dev;
    if (!peerCtx || peer_dev < 0 || peer_dev >= g_ndevs || peer_dev == cur_dev) return CUDA_ERROR_INVALID_VALUE;
    if (!(g_devs[cur_dev].peer_enabled_mask & (1ULL << peer_dev))) return (CUresult)705; /* CUDA_ERROR_PEER_ACCESS_NOT_ENABLED */
    g_devs[cur_dev].peer_enabled_mask &= ~(1ULL << peer_dev);
    int unmapped = 0;
    for (int i = 0; i < GCL_MAX_BUFS; i++) {
        uint64_t bva = 0;
        size_t blen = 0;
        EnterCriticalSection(&g_cs);
        if (g_bufs[i].used && g_bufs[i].dev == peer_dev && (g_bufs[i].peer_mapped_mask & (1ULL << cur_dev))) {
            bva = g_bufs[i].va;
            blen = g_bufs[i].len;
            g_bufs[i].peer_mapped_mask &= ~(1ULL << cur_dev);
            if (g_bufs[i].is_vmm) gcl_cuda_rs_vmm_mgr_set_peer_bit(bva, cur_dev, 0);
        }
        LeaveCriticalSection(&g_cs);
        if (bva && blen) {
            gcl_peer_unmap_one(cur_dev, bva, blen, 1);
            InterlockedDecrement(&g_devs[peer_dev].peer_imported_count);
            unmapped++;
        }
    }
    if (unmapped > 0) {
        gcl_peer_flush_tlb(cur_dev);
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGetErrorName(CUresult error, const char **pStr) { if (pStr) *pStr = error == 0 ? "CUDA_SUCCESS" : "CUDA_ERROR"; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuGetErrorString(CUresult error, const char **pStr) { if (pStr) *pStr = error == 0 ? "no error" : "GCL6-nvcuda error"; return CUDA_SUCCESS; }
static int et_stub_log(int slot, uint64_t a0, uint64_t a1, uint64_t a2) {
    if (nlog_enabled()) {
        uintptr_t ra = (uintptr_t)_ReturnAddress();
        HMODULE exe = GetModuleHandleA(NULL);
        fprintf(stderr, "[et] slot=%d ra=exe+0x%llx a0=0x%llx a1=0x%llx a2=0x%llx\n",
                slot, (unsigned long long)(ra - (uintptr_t)exe),
                (unsigned long long)a0, (unsigned long long)a1, (unsigned long long)a2);
        fflush(stderr);
    }
    return 0;
}
static uint64_t g_et_ctx_store[1024] = { 0 };
static SRWLOCK g_et_lock = SRWLOCK_INIT;
static uint8_t g_et_s6_buf[4096] = { 0 };
#include <intrin.h>

static void *get_et_primary_ctx(int dev) {
    if (dev < 0 || dev >= GCL_MAX_DEVS) return NULL;
    void *fast = g_et_primary_ctx[dev];
    if (fast) return fast;
    AcquireSRWLockExclusive(&g_et_lock);
    if (!g_et_primary_ctx[dev]) {
        uint8_t *buf = (uint8_t *)calloc(1, 4096);
        if (buf) {
            InitializeCriticalSection((CRITICAL_SECTION *)(buf + 0x28));
            *(uint32_t *)(buf + 0x68) = (uint32_t)(dev + 1);
        }
        g_et_primary_ctx[dev] = buf;
    }
    void *ctx = g_et_primary_ctx[dev];
    ReleaseSRWLockExclusive(&g_et_lock);
    return ctx;
}

static const void *g_et_6bd5[25];
static int et_6bd5_s2(uint64_t a0, uint64_t a1, uint64_t a2) {
    if (nlog_enabled()) {
        uint64_t v0 = (a0 > 0x10000ULL) ? *(const uint64_t *)(uintptr_t)a0 : 0;
        uint64_t v1 = (a1 > 0x10000ULL) ? *(const uint64_t *)(uintptr_t)a1 : 0;
        uintptr_t ra = (uintptr_t)_ReturnAddress();
        HMODULE exe = GetModuleHandleA(NULL);
        fprintf(stderr, "[et] 6bd5 slot=2 ra=exe+0x%llx a0=0x%llx(*=0x%llx) a1=0x%llx(*=0x%llx) a2=0x%llx\n",
                (unsigned long long)(ra - (uintptr_t)exe),
                (unsigned long long)a0, (unsigned long long)v0,
                (unsigned long long)a1, (unsigned long long)v1,
                (unsigned long long)a2);
        fflush(stderr);
    }
    if (a0 <= 0x10000ULL) return 0;
    int dev = (int)(uint32_t)a1;
    if (!g_inited) cuInit(0);
    if (dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_DEVICE;
    void *ctx = get_et_primary_ctx(dev);
    *(uint64_t *)(uintptr_t)a0 = (uint64_t)(uintptr_t)ctx;
    return ctx ? 0 : CUDA_ERROR_OUT_OF_MEMORY;
}
static int et_a094_s2(uint64_t a0, uint64_t a1, uint64_t a2) {
    (void)a2;
    if (a0 > 0x10000ULL) *(uint64_t *)(uintptr_t)a0 = (uint64_t)(uintptr_t)g_et_ctx_store;
    if (a1 > 0x10000ULL) *(uint64_t *)(uintptr_t)a1 = 0x400ULL;
    return 0;
}
static int et_s6_impl(uint64_t a0, uint64_t a1, uint64_t a2) {
    if (nlog_enabled()) {
        uintptr_t ra = (uintptr_t)_ReturnAddress();
        HMODULE exe = GetModuleHandleA(NULL);
        fprintf(stderr, "[et] slot=6 ra=exe+0x%llx a0=0x%llx a1=0x%llx a2=0x%llx store=0x%llx\n",
                (unsigned long long)(ra - (uintptr_t)exe),
                (unsigned long long)a0, (unsigned long long)a1, (unsigned long long)a2,
                (unsigned long long)(uintptr_t)&g_et_ctx_store[12]);
        fflush(stderr);
    }
    if (a0) *(uint64_t *)(uintptr_t)a0 = (uint64_t)(uintptr_t)g_et_s6_buf;
    if (a1) *(uint64_t *)(uintptr_t)a1 = 0x20ULL; /* >= 0x0E */
    return 0;
}

static const uint8_t g_md2_s[256] = {
    41,46,67,201,162,216,124,1,61,54,84,161,236,240,6,19,
    98,167,5,243,192,199,115,140,152,147,43,217,188,76,130,202,
    30,155,87,60,253,212,224,22,103,66,111,24,138,23,229,18,
    190,78,196,214,218,158,222,73,160,251,245,142,187,47,238,122,
    169,104,121,145,21,178,7,63,148,194,16,137,11,34,95,33,
    128,127,93,154,90,144,50,39,53,62,204,231,191,247,151,3,
    255,25,48,179,72,165,181,209,215,94,146,42,172,86,170,198,
    79,184,56,210,150,164,125,182,118,252,107,226,156,116,4,241,
    69,157,112,89,100,113,135,32,134,91,207,101,230,45,168,2,
    27,96,37,173,174,176,185,246,28,70,97,105,52,64,126,15,
    85,71,163,35,221,81,175,58,195,92,249,206,186,197,234,38,
    44,83,13,110,133,40,132,9,211,223,205,244,65,129,77,82,
    106,220,55,200,108,193,171,250,36,225,123,8,12,189,177,74,
    120,136,149,139,227,99,232,109,233,203,213,254,59,0,29,57,
    242,239,183,14,102,88,208,228,166,119,114,248,235,117,75,10,
    49,68,80,180,143,237,31,26,219,153,141,51,159,17,131,20
};
typedef struct { uint8_t X[48], C[16], pos, L; } gcl_md2_ctx;
static void gcl_md2_init(gcl_md2_ctx *c) { memset(c, 0, sizeof(*c)); }
static void gcl_md2_update(gcl_md2_ctx *c, const uint8_t *data, size_t len) {
    for (size_t i = 0; i < len; i++) {
        uint8_t b = data[i];
        c->X[16 + c->pos] = b;
        c->X[32 + c->pos] = (uint8_t)(b ^ c->X[c->pos]);
        c->L = (uint8_t)(c->C[c->pos] ^ g_md2_s[b ^ c->L]);
        c->C[c->pos] = c->L;
        c->pos = (uint8_t)((c->pos + 1) & 15);
        if (c->pos == 0) {
            uint8_t t = 0;
            for (int r = 0; r < 18; r++) {
                for (int j = 0; j < 48; j++) {
                    c->X[j] = (uint8_t)(c->X[j] ^ g_md2_s[t]);
                    t = c->X[j];
                }
                t = (uint8_t)(t + r);
            }
        }
    }
}
static void gcl_md2_final(gcl_md2_ctx *c, uint8_t out[16]) {
    uint8_t pad = (uint8_t)(16 - c->pos);
    for (uint8_t i = 0; i < pad; i++) gcl_md2_update(c, &pad, 1);
    uint8_t chk[16];
    memcpy(chk, c->C, 16);
    gcl_md2_update(c, chk, 16);
    memcpy(out, c->X, 16);
}

static HMODULE g_self_hmod = NULL;
static const void *g_et_6bd5[25];
static const void *g_et_d408[25];
static int et_d408_s1(uint64_t a0, uint64_t a1, uint64_t a2) {
    static const uint8_t ktbl[64] = {
        0x6B,0xCF,0x32,0x0F,0xA4,0x49,0xD3,0xA8,0x33,0xF8,0xD0,0x8E,0x12,0x4E,0xA8,0x00,
        0xEB,0x94,0x2C,0x8F,0x34,0x49,0xDE,0xF6,0xBF,0x29,0x91,0x20,0xC7,0x65,0xF6,0xBA,
        0x78,0x5C,0x66,0x27,0xA7,0xB2,0x73,0x92,0xDB,0x22,0x1E,0x20,0x14,0x6F,0x87,0xFF,
        0xA5,0xC3,0x18,0x01,0x66,0x64,0xA5,0x0E,0x70,0x51,0x52,0xA7,0x80,0x4B,0xDF,0xEF
    };
    if (!a2) return 0;
    uint8_t key[16] = { 0 };
    uint8_t idx = 0x0D, st = 0x8B;
    do {
        uint8_t a = ktbl[idx], b = ktbl[idx + 16], c = ktbl[idx + 32], d = ktbl[idx + 48];
        uint8_t dl = (uint8_t)(b ^ a ^ st);
        uint8_t r9 = (uint8_t)(d ^ c ^ b);
        st = (uint8_t)~(st ^ r9);
        key[dl >> 4] = r9;
        idx = (uint8_t)(dl & 0x0F);
    } while (idx != 0x0D);

    uint8_t hdr[48];
    uint32_t dver = (uint32_t)GCL_CUDA_DRIVER_VERSION, rver = (uint32_t)a0;
    uint32_t pid = GetCurrentProcessId(), tid = GetCurrentThreadId();
    uint64_t mod = (uint64_t)(uintptr_t)g_et_6bd5;
    uint64_t etp = (uint64_t)(uintptr_t)g_et_d408;
    uint64_t fn1 = (uint64_t)(uintptr_t)et_d408_s1;
    memcpy(hdr + 0x00, &dver, 4);
    memcpy(hdr + 0x04, &rver, 4);
    memcpy(hdr + 0x08, &pid, 4);
    memcpy(hdr + 0x0C, &tid, 4);
    memcpy(hdr + 0x10, &mod, 8);
    memcpy(hdr + 0x18, &etp, 8);
    memcpy(hdr + 0x20, &fn1, 8);
    memcpy(hdr + 0x28, &a1, 8);

    gcl_md2_ctx mc;
    gcl_md2_init(&mc);
    uint8_t ipad[16], opad[16], inner[16];
    for (int i = 0; i < 16; i++) { ipad[i] = (uint8_t)(key[i] ^ 0x36); opad[i] = (uint8_t)(key[i] ^ 0x5C); }
    gcl_md2_update(&mc, ipad, 16);
    gcl_md2_update(&mc, hdr, 48);
    for (int d = 0; d < g_ndevs; d++) {
        uint8_t devblk[28] = { 0 };
        cuDeviceGetUuid(devblk, d);
        uint32_t dom = 0, bus = (uint32_t)((g_devs[d].bdf >> 8) & 0xff), dev = (uint32_t)((g_devs[d].bdf >> 3) & 0x1f);
        memcpy(devblk + 16, &dom, 4);
        memcpy(devblk + 20, &bus, 4);
        memcpy(devblk + 24, &dev, 4);
        gcl_md2_update(&mc, devblk, 28);
    }
    gcl_md2_final(&mc, inner);
    gcl_md2_init(&mc);
    gcl_md2_update(&mc, opad, 16);
    gcl_md2_update(&mc, inner, 16);
    gcl_md2_final(&mc, (uint8_t *)(uintptr_t)a2);
    NLOG("[et] d408 slot=1 ver=0x%x devs=%d\n", rver, g_ndevs);
    return 0;
}

BOOL WINAPI DllMain(HINSTANCE hinst, DWORD reason, LPVOID reserved) {
    (void)reserved;
    if (reason == DLL_PROCESS_ATTACH) {
        g_self_hmod = hinst;
        InitializeCriticalSection((CRITICAL_SECTION *)(g_et_s6_buf + 0x28));
        if (nlog_enabled()) {
            fprintf(stderr, "[nvcuda] ATTACH base=0x%llx\n", (unsigned long long)(uintptr_t)hinst);
            fflush(stderr);
        }
    } else if (reason == DLL_PROCESS_DETACH) {
        if (gcl_env_flags() & GCL_ENV_PROF) {
            gcl_rs_prof_snapshot snap;
            if (gcl_cuda_rs_prof_snapshot(&snap)) {
                fprintf(stderr,
                        "[gcl6-prof] kern=%llu graph=%llu p2p(um=%llu/kmd=%llu) d2h(um=%llu/kmd=%llu) h2d(um=%llu/kmd=%llu) ioctl=%llu ptx(jit=%llu/hit=%llu) sync=%llu\n",
                        (unsigned long long)snap.kernel_launches,
                        (unsigned long long)snap.graph_launches,
                        (unsigned long long)snap.p2p_um_gr_copies,
                        (unsigned long long)snap.p2p_kmd_copies,
                        (unsigned long long)snap.d2h_um_copies,
                        (unsigned long long)snap.d2h_kmd_copies,
                        (unsigned long long)snap.h2d_um_copies,
                        (unsigned long long)snap.h2d_kmd_copies,
                        (unsigned long long)snap.kmd_ioctls,
                        (unsigned long long)snap.ptx_jit_compiles,
                        (unsigned long long)snap.ptx_jit_cache_hits,
                        (unsigned long long)snap.sync_waits);
                fflush(stderr);
            }
            if (gcl_env_flags() & GCL_ENV_PROF_VERBOSE) {
                uint64_t ops[64];
                size_t nops = gcl_cuda_rs_prof_snapshot_ioctl_ops(ops, 64U);
                uint32_t order[64];
                size_t nz = 0U;
                for (size_t i = 0U; i < nops; i++) {
                    if (ops[i] != 0ULL) order[nz++] = (uint32_t)i;
                }
                for (size_t i = 0U; i < nz; i++) {
                    size_t best = i;
                    for (size_t j = i + 1U; j < nz; j++) {
                        if (ops[order[j]] > ops[order[best]]) best = j;
                    }
                    if (best != i) {
                        uint32_t tmp = order[i];
                        order[i] = order[best];
                        order[best] = tmp;
                    }
                }
                if (nz > 0U) {
                    fprintf(stderr, "[gcl6-prof-ops]");
                    for (size_t i = 0U; i < nz; i++) {
                        fprintf(stderr, " op%u=%llu", (unsigned)order[i], (unsigned long long)ops[order[i]]);
                    }
                    fprintf(stderr, "\n");
                    fflush(stderr);
                }
            }
        }
        gcl_vram_cache_drain_all_detach(reserved != NULL);
        if (nlog_enabled()) {
            fprintf(stderr, "[nvcuda] DETACH reserved=%p\n", reserved);
            fflush(stderr);
        }
    }
    return TRUE;
}
#define ET_STUB(N) static int et_s##N(uint64_t a0, uint64_t a1, uint64_t a2) { return et_stub_log(N, a0, a1, a2); }
ET_STUB(0) ET_STUB(1)              ET_STUB(3)  ET_STUB(4)  ET_STUB(5)              ET_STUB(7)  ET_STUB(8)
ET_STUB(9)  ET_STUB(10) ET_STUB(11) ET_STUB(12) ET_STUB(13) ET_STUB(14) ET_STUB(15) ET_STUB(16)
ET_STUB(17) ET_STUB(18) ET_STUB(19) ET_STUB(20) ET_STUB(21) ET_STUB(22) ET_STUB(23) ET_STUB(24)
ET_STUB(2) ET_STUB(6)

static int et_misc_s2(uint64_t a0, uint64_t a1, uint64_t a2) {
    if (nlog_enabled()) {
        uintptr_t ra = (uintptr_t)_ReturnAddress();
        HMODULE exe = GetModuleHandleA(NULL);
        fprintf(stderr, "[et] misc slot=2 ra=exe+0x%llx a0=0x%llx a1=0x%llx a2=0x%llx\n",
                (unsigned long long)(ra - (uintptr_t)exe),
                (unsigned long long)a0, (unsigned long long)a1, (unsigned long long)a2);
        fflush(stderr);
    }
    if (a0 > 0x10000ULL && !a1) {
        *(uint64_t *)(uintptr_t)a0 = 0;
        return CUDA_ERROR_NOT_FOUND;
    }
    return 0;
}

/* Context-Local Storage (CU_ETID_ContextLocalStorage: c693336e-1121-df11-a8c3-68f355d89593) */
#define GCL_MAX_CLS 1024
typedef struct {
    int used;
    int dev;
    uint64_t key;
    uint64_t val;
    uint64_t dtor;
} gcl_cls_entry;
static gcl_cls_entry g_cls[GCL_MAX_CLS];

static int et_c693_set(uint64_t ctx, uint64_t key, uint64_t val, uint64_t dtor) {
    int dev = ctx_to_dev((CUcontext)(uintptr_t)ctx);
    int free_idx = -1;
    if (g_cs_init) EnterCriticalSection(&g_cs);
    for (int i = 0; i < GCL_MAX_CLS; i++) {
        if (g_cls[i].used) {
            if (g_cls[i].dev == dev && g_cls[i].key == key) {
                g_cls[i].val = val;
                g_cls[i].dtor = dtor;
                if (g_cs_init) LeaveCriticalSection(&g_cs);
                return CUDA_SUCCESS;
            }
        } else if (free_idx < 0) {
            free_idx = i;
        }
    }
    if (free_idx < 0) {
        if (g_cs_init) LeaveCriticalSection(&g_cs);
        return CUDA_ERROR_OUT_OF_MEMORY;
    }
    g_cls[free_idx].used = 1;
    g_cls[free_idx].dev = dev;
    g_cls[free_idx].key = key;
    g_cls[free_idx].val = val;
    g_cls[free_idx].dtor = dtor;
    if (g_cs_init) LeaveCriticalSection(&g_cs);
    return CUDA_SUCCESS;
}

static int et_c693_rem(uint64_t ctx, uint64_t key) {
    int dev = ctx_to_dev((CUcontext)(uintptr_t)ctx);
    if (g_cs_init) EnterCriticalSection(&g_cs);
    for (int i = 0; i < GCL_MAX_CLS; i++) {
        if (g_cls[i].used && g_cls[i].dev == dev && g_cls[i].key == key) {
            g_cls[i].used = 0;
            g_cls[i].key = 0;
            g_cls[i].val = 0;
            g_cls[i].dtor = 0;
            break;
        }
    }
    if (g_cs_init) LeaveCriticalSection(&g_cs);
    return CUDA_SUCCESS;
}

static int et_c693_get(uint64_t out_ptr, uint64_t ctx, uint64_t key) {
    if (!out_ptr) return CUDA_ERROR_INVALID_VALUE;
    int dev = ctx_to_dev((CUcontext)(uintptr_t)ctx);
    if (g_cs_init) EnterCriticalSection(&g_cs);
    for (int i = 0; i < GCL_MAX_CLS; i++) {
        if (g_cls[i].used && g_cls[i].dev == dev && g_cls[i].key == key) {
            *(uint64_t *)(uintptr_t)out_ptr = g_cls[i].val;
            if (g_cs_init) LeaveCriticalSection(&g_cs);
            return CUDA_SUCCESS;
        }
    }
    if (g_cs_init) LeaveCriticalSection(&g_cs);
    *(uint64_t *)(uintptr_t)out_ptr = 0;
    return CUDA_ERROR_NOT_FOUND;
}

static const void *g_et_c693[25] = {
    (const void *)et_c693_set, (const void *)et_c693_rem, (const void *)et_c693_get,
    (const void *)et_s3,  (const void *)et_s4,  (const void *)et_s5,  (const void *)et_s6,
    (const void *)et_s7,  (const void *)et_s8,  (const void *)et_s9,  (const void *)et_s10,
    (const void *)et_s11, (const void *)et_s12, (const void *)et_s13, (const void *)et_s14,
    (const void *)et_s15, (const void *)et_s16, (const void *)et_s17, (const void *)et_s18,
    (const void *)et_s19, (const void *)et_s20, (const void *)et_s21, (const void *)et_s22,
    (const void *)et_s23, (const void *)et_s24
};

static const void *g_et_6bd5[25] = {
    (const void *)(uintptr_t)sizeof(g_et_6bd5),
    (const void *)et_s1,  (const void *)et_6bd5_s2, (const void *)et_s3,  (const void *)et_s4,
    (const void *)et_s5,  (const void *)et_s6,      (const void *)et_s7,  (const void *)et_s8,
    (const void *)et_s9,  (const void *)et_s10,     (const void *)et_s11, (const void *)et_s12,
    (const void *)et_s13, (const void *)et_s14,     (const void *)et_s15, (const void *)et_s16,
    (const void *)et_s17, (const void *)et_s18,     (const void *)et_s19, (const void *)et_s20,
    (const void *)et_s21, (const void *)et_s22,     (const void *)et_s23, (const void *)et_s24
};
static const void *g_et_a094[25] = {
    (const void *)(uintptr_t)sizeof(g_et_a094),
    (const void *)et_s1,  (const void *)et_a094_s2, (const void *)et_s3,  (const void *)et_s4,
    (const void *)et_s5,  (const void *)et_s6_impl, (const void *)et_s7,  (const void *)et_s8,
    (const void *)et_s9,  (const void *)et_s10,     (const void *)et_s11, (const void *)et_s12,
    (const void *)et_s13, (const void *)et_s14,     (const void *)et_s15, (const void *)et_s16,
    (const void *)et_s17, (const void *)et_s18,     (const void *)et_s19, (const void *)et_s20,
    (const void *)et_s21, (const void *)et_s22,     (const void *)et_s23, (const void *)et_s24
};
/* Export table 6e163fbe slot 7: enumerate functions in a CUmodule.
 * Signature (verified on Native libcuda.so.1 with libcufft):
 *   int et_6e16_s7(CUcontext ctx, CUmodule mod, void (*cb)(void *ud, CUfunction fn, const char *name), void *ud)
 * Calls cb(ud, fn, name) for each kernel in mod and returns the number of functions enumerated. */
typedef void (*et_6e16_s7_cb_t)(void *ud, CUfunction fn, const char *name);
static int et_6e16_s7(uint64_t a0, uint64_t a1, uint64_t a2, uint64_t a3) {
    (void)a0;
    CUmodule hmod = (CUmodule)(uintptr_t)a1;
    et_6e16_s7_cb_t cb = (et_6e16_s7_cb_t)(uintptr_t)a2;
    void *ud = (void *)(uintptr_t)a3;
    if (!hmod || !cb) return 0;
    uint64_t hm = (uint64_t)(uintptr_t)hmod;
    gcl_rs_mod_info mi;
    if (gcl_cuda_rs_mod_get_info(hm, &mi) != CUDA_SUCCESS) return 0;
    if (!mi.cubin_ptr && mi.comp_buf_ptr) {
        mod_ensure_cubin(hmod);
        if (gcl_cuda_rs_mod_get_info(hm, &mi) != CUDA_SUCCESS) return 0;
    }
    if (!mi.cubin_ptr || mi.cubin_len < sizeof(Elf64_Ehdr)) return 0;
    const uint8_t *b = (const uint8_t *)(uintptr_t)mi.cubin_ptr;
    gcl_rs_elf64_hdr ehi;
    if (!gcl_cuda_rs_elf64_parse_header(b, mi.cubin_len, &ehi) || !ehi.e_shoff || !ehi.e_shnum) return 0;
    const Elf64_Shdr *sh = (const Elf64_Shdr *)(b + ehi.e_shoff);
    const char *shstr = (const char *)(b + sh[ehi.e_shstrndx].sh_offset);
    int count = 0;
    for (int i = 0; i < (int)ehi.e_shnum; i++) {
        const char *nm = shstr + sh[i].sh_name;
        if (strncmp(nm, ".text.", 6) != 0) continue;
        CUfunction hf = NULL;
        if (cuModuleGetFunction(&hf, hmod, nm + 6) == CUDA_SUCCESS && hf) {
            cb(ud, hf, nm + 6);
            count++;
        }
    }
    return count;
}
static const void *g_et_6e16[25] = {
    (const void *)(uintptr_t)sizeof(g_et_6e16),
    (const void *)et_s1,  (const void *)et_misc_s2, (const void *)et_s3,  (const void *)et_s4,
    (const void *)et_s5,  (const void *)et_s6,      (const void *)et_6e16_s7, (const void *)et_s8,
    (const void *)et_s9,  (const void *)et_s10,     (const void *)et_s11, (const void *)et_s12,
    (const void *)et_s13, (const void *)et_s14,     (const void *)et_s15, (const void *)et_s16,
    (const void *)et_s17, (const void *)et_s18,     (const void *)et_s19, (const void *)et_s20,
    (const void *)et_s21, (const void *)et_s22,     (const void *)et_s23, (const void *)et_s24
};
static const void *g_et_misc[25] = {
    (const void *)et_s0,  (const void *)et_s1,  (const void *)et_misc_s2, (const void *)et_s3,  (const void *)et_s4,
    (const void *)et_s5,  (const void *)et_s6,  (const void *)et_s7,  (const void *)et_s8,
    (const void *)et_s9,  (const void *)et_s10, (const void *)et_s11, (const void *)et_s12,
    (const void *)et_s13, (const void *)et_s14, (const void *)et_s15, (const void *)et_s16,
    (const void *)et_s17, (const void *)et_s18, (const void *)et_s19, (const void *)et_s20,
    (const void *)et_s21, (const void *)et_s22, (const void *)et_s23, (const void *)et_s24
};

static const void *g_et_d408[25] = {
    (const void *)(uintptr_t)sizeof(g_et_d408),
    (const void *)et_d408_s1, (const void *)et_s2,  (const void *)et_s3,  (const void *)et_s4,
    (const void *)et_s5,     (const void *)et_s6,  (const void *)et_s7,  (const void *)et_s8,
    (const void *)et_s9,     (const void *)et_s10, (const void *)et_s11, (const void *)et_s12,
    (const void *)et_s13,    (const void *)et_s14, (const void *)et_s15, (const void *)et_s16,
    (const void *)et_s17,    (const void *)et_s18, (const void *)et_s19, (const void *)et_s20,
    (const void *)et_s21,    (const void *)et_s22, (const void *)et_s23, (const void *)et_s24
};

static HMODULE g_hybrid_hmod = NULL;
static volatile LONG g_hybrid_ref = 0;

static HMODULE load_hybrid_dll(const char *dllName) {
    if (!dllName || !dllName[0]) return NULL;
    const char *base = dllName;
    for (const char *p = dllName; *p; p++) {
        if (*p == '\\' || *p == '/') base = p + 1;
    }
    if (!base[0]) return NULL;

    HMODULE h = LoadLibraryA(base);
    if (h) return h;

    char cand[MAX_PATH];
    if (g_self_hmod) {
        DWORD n = GetModuleFileNameA(g_self_hmod, cand, MAX_PATH);
        if (n > 0 && n < MAX_PATH) {
            char *sl = strrchr(cand, '\\');
            if (sl) {
                sl[1] = '\0';
                if (strlen(cand) + strlen(base) + 1 < MAX_PATH) {
                    strcat(cand, base);
                    h = LoadLibraryA(cand);
                    if (h) return h;
                }
            }
        }
    }

    /* Fallback 1: DriverStore nv_disp* (pick newest match by ftLastWriteTime) */
    {
        WIN32_FIND_DATAA fd;
        HANDLE hf = FindFirstFileA("C:\\Windows\\System32\\DriverStore\\FileRepository\\nv_disp*", &fd);
        if (hf != INVALID_HANDLE_VALUE) {
            FILETIME bestTime = { 0, 0 };
            char bestPath[MAX_PATH] = { 0 };
            do {
                if (!(fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY)) continue;
                int len = snprintf(cand, MAX_PATH, "C:\\Windows\\System32\\DriverStore\\FileRepository\\%s\\%s", fd.cFileName, base);
                if (len > 0 && len < MAX_PATH) {
                    WIN32_FILE_ATTRIBUTE_DATA fad;
                    if (GetFileAttributesExA(cand, GetFileExInfoStandard, &fad) &&
                        !(fad.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY)) {
                        if (!bestPath[0] || CompareFileTime(&fad.ftLastWriteTime, &bestTime) > 0) {
                            bestTime = fad.ftLastWriteTime;
                            strcpy(bestPath, cand);
                        }
                    }
                }
            } while (FindNextFileA(hf, &fd));
            FindClose(hf);
            if (bestPath[0]) {
                h = LoadLibraryA(bestPath);
                if (h) return h;
            }
        }
    }

    /* Fallback 2: CUDA Toolkit v13*\bin\<dll> */
    {
        WIN32_FIND_DATAA fd;
        HANDLE hf = FindFirstFileA("C:\\Program Files\\NVIDIA GPU Computing Toolkit\\CUDA\\v13*", &fd);
        if (hf != INVALID_HANDLE_VALUE) {
            do {
                if (!(fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY)) continue;
                int len = snprintf(cand, MAX_PATH, "C:\\Program Files\\NVIDIA GPU Computing Toolkit\\CUDA\\%s\\bin\\%s", fd.cFileName, base);
                if (len > 0 && len < MAX_PATH && GetFileAttributesA(cand) != INVALID_FILE_ATTRIBUTES) {
                    h = LoadLibraryA(cand);
                    if (h) break;
                }
            } while (FindNextFileA(hf, &fd));
            FindClose(hf);
            if (h) return h;
        }
    }
    return NULL;
}

static int et_dd9e_s1(uint64_t a0, uint64_t a1, uint64_t a2) {
    const char *dllName = (const char *)(uintptr_t)a0;
    void **outProc = (void **)(uintptr_t)a1;
    uint64_t *outHandle = (uint64_t *)(uintptr_t)a2;
    if (!dllName || !outProc) return CUDA_ERROR_INVALID_VALUE;
    AcquireSRWLockExclusive(&g_et_lock);
    if (!g_hybrid_hmod) {
        g_hybrid_hmod = load_hybrid_dll(dllName);
    }
    if (!g_hybrid_hmod) {
        *outProc = NULL;
        ReleaseSRWLockExclusive(&g_et_lock);
        return 0x130;
    }
    FARPROC fn = GetProcAddress(g_hybrid_hmod, "__cudaGetProcAddress");
    if (!fn) {
        *outProc = NULL;
        ReleaseSRWLockExclusive(&g_et_lock);
        return 0x130;
    }
    g_hybrid_ref++;
    *outProc = (void *)fn;
    if (outHandle) *outHandle = 0x1201AEA0ULL;
    LONG ref = g_hybrid_ref;
    ReleaseSRWLockExclusive(&g_et_lock);
    NLOG("[et] dd9e slot=1 dll=%s proc=%p ref=%ld\n", dllName, fn, (long)ref);
    return 0;
}

static int et_dd9e_s2(uint64_t a0, uint64_t a1, uint64_t a2) {
    (void)a1; (void)a2;
    if (a0 == 0x1201AEA0ULL) {
        AcquireSRWLockExclusive(&g_et_lock);
        if (g_hybrid_ref > 0 && --g_hybrid_ref == 0 && g_hybrid_hmod) {
            FreeLibrary(g_hybrid_hmod);
            g_hybrid_hmod = NULL;
        }
        ReleaseSRWLockExclusive(&g_et_lock);
    }
    return 0;
}

static const void *g_et_dd9e[3] = {
    (const void *)(uintptr_t)sizeof(g_et_dd9e),
    (const void *)et_dd9e_s1,
    (const void *)et_dd9e_s2
};

static __declspec(thread) void *g_tls_et_ctx = NULL;

static int et_42d8_s1(uint64_t a0, uint64_t a1, uint64_t a2) {
    (void)a1; (void)a2;
    g_tls_et_ctx = (void *)(uintptr_t)a0;
    if (a0) {
        int d = ctx_to_dev((CUcontext)(uintptr_t)a0);
        if (d >= 0 && d < g_ndevs) g_cur_dev = d;
    }
    return 0;
}

static int et_42d8_s2(uint64_t a0, uint64_t a1, uint64_t a2) {
    (void)a1; (void)a2;
    if (!a0) return CUDA_ERROR_INVALID_VALUE;
    void *c = g_tls_et_ctx;
    if (!c) {
        if (!g_inited) cuInit(0);
        if (g_ndevs > 0) c = get_et_primary_ctx(g_cur_dev);
    }
    *(uint64_t *)(uintptr_t)a0 = (uint64_t)(uintptr_t)c;
    return 0;
}

static const void *g_et_42d8[3] = {
    (const void *)(uintptr_t)sizeof(g_et_42d8),
    (const void *)et_42d8_s1,
    (const void *)et_42d8_s2
};

static int et_2131_s4(uint64_t a0, uint64_t a1, uint64_t a2) {
    (void)a2;
    if (!a1) return CUDA_ERROR_UNKNOWN;
    uint64_t id = 0;
    if (a0) {
        int d = ctx_to_dev((CUcontext)(uintptr_t)a0);
        id = (uint64_t)(d + 1);
    }
    *(uint64_t *)(uintptr_t)a1 = id;
    return 0;
}

/* cuBLAS 13 resolves a stream before looking up its workspace. The
 * opaque result stays inside the 2131 resolve/query pair. Use the same
 * monotonic ID namespace as cuStreamGetId, even for default streams. */
static volatile LONG64 g_legacy_ids[GCL_MAX_DEVS];
static __declspec(thread) LONG64 g_ptds_ids[GCL_MAX_DEVS];

static int gcl_resolve_id_slot(int dev, CUstream stream, int per_thread, const unsigned long long **out) {
    if (!out) return CUDA_ERROR_INVALID_VALUE;
    if (dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_CONTEXT;
    if ((uintptr_t)stream <= 2U) {
        if ((uintptr_t)stream == 2U || (!stream && per_thread)) {
            if (!g_ptds_ids[dev]) g_ptds_ids[dev] = (LONG64)gcl_cuda_rs_stream_next_id();
            *out = (const unsigned long long *)&g_ptds_ids[dev];
        } else {
            if (!InterlockedCompareExchange64(&g_legacy_ids[dev], 0, 0)) {
                LONG64 id = (LONG64)gcl_cuda_rs_stream_next_id();
                InterlockedCompareExchange64(&g_legacy_ids[dev], id, 0);
            }
            *out = (const unsigned long long *)&g_legacy_ids[dev];
        }
    } else {
        gcl_rs_stream_info si;
        if (gcl_cuda_rs_stream_get_info((uint64_t)(uintptr_t)stream, &si) != CUDA_SUCCESS ||
            si.dev != dev || si.slot_idx >= 1024U) {
            return CUDA_ERROR_INVALID_VALUE;
        }
        g_stream_id_slots[si.slot_idx] = (unsigned long long)si.stream_id;
        *out = &g_stream_id_slots[si.slot_idx];
    }
    return CUDA_SUCCESS;
}
static int et_2131_s51(CUcontext ctx, CUstream stream, const unsigned long long **out, unsigned char per_thread) {
    return gcl_resolve_id_slot(gcl_context_ordinal(ctx), stream, per_thread, out);
}
static int et_2131_s39(CUcontext ctx, const unsigned long long *slot, unsigned long long *out) {
    int dev = gcl_context_ordinal(ctx);
    if (dev < 0) return CUDA_ERROR_INVALID_CONTEXT;
    if (!slot || !out) return CUDA_ERROR_INVALID_VALUE;
    if (slot != (const unsigned long long *)&g_legacy_ids[dev] &&
        slot != (const unsigned long long *)&g_ptds_ids[dev]) {
        if (slot < g_stream_id_slots || slot >= g_stream_id_slots + 1024 ||
            (((uintptr_t)slot - (uintptr_t)g_stream_id_slots) % sizeof(g_stream_id_slots[0])) != 0) {
            return CUDA_ERROR_INVALID_VALUE;
        }
        uint32_t sidx = (uint32_t)(slot - g_stream_id_slots);
        if (!gcl_cuda_rs_stream_slot_matches_dev(sidx, dev, (uint64_t)(*slot))) {
            return CUDA_ERROR_INVALID_VALUE;
        }
    }
    *out = *slot;
    return CUDA_SUCCESS;
}

static int et_2131_unsupported(void) { return CUDA_ERROR_NOT_SUPPORTED; }

static const void *g_et_2131[64] = {
    (const void *)(uintptr_t)sizeof(g_et_2131),
    (const void *)et_s1,  (const void *)et_s2,  (const void *)et_s3,  (const void *)et_2131_s4,
    (const void *)et_s5,  (const void *)et_s6,  (const void *)et_s7,  (const void *)et_s8,
    (const void *)et_s9,  (const void *)et_s10, (const void *)et_s11, (const void *)et_s12,
    (const void *)et_s13, (const void *)et_s14, (const void *)et_s15, (const void *)et_s16,
    (const void *)et_s17, (const void *)et_s18, (const void *)et_s19, (const void *)et_s20,
    (const void *)et_s21, (const void *)et_s22, (const void *)et_s23, (const void *)et_s24,
    (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported,
    (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported,
    (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported,
    (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_s39, (const void *)et_2131_unsupported,
    (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported,
    (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported,
    (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_s51, (const void *)et_2131_unsupported,
    (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported,
    (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported,
    (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported
};

DLLEXPORT CUresult cuGetExportTable(const void **ppExportTable, const void *pExportTableId) {
    if (pExportTableId && nlog_enabled()) {
        const uint8_t *u = (const uint8_t *)pExportTableId;
        fprintf(stderr, "[nvcuda] cuGetExportTable uuid=%02x%02x%02x%02x-%02x%02x-%02x%02x-%02x%02x-%02x%02x%02x%02x%02x%02x\n",
                u[0],u[1],u[2],u[3],u[4],u[5],u[6],u[7],u[8],u[9],u[10],u[11],u[12],u[13],u[14],u[15]);
        fflush(stderr);
    }
    if (ppExportTable && pExportTableId) {
        switch (gcl_cuda_rs_export_table_lookup((const uint8_t *)pExportTableId)) {
            case GCL_RS_ET_D408: *ppExportTable = g_et_d408; return CUDA_SUCCESS;
            case GCL_RS_ET_6BD5: *ppExportTable = g_et_6bd5; return CUDA_SUCCESS;
            case GCL_RS_ET_A094: *ppExportTable = g_et_a094; return CUDA_SUCCESS;
            case GCL_RS_ET_C693: *ppExportTable = g_et_c693; return CUDA_SUCCESS;
            case GCL_RS_ET_DD9E: *ppExportTable = g_et_dd9e; return CUDA_SUCCESS;
            case GCL_RS_ET_42D8: *ppExportTable = g_et_42d8; return CUDA_SUCCESS;
            case GCL_RS_ET_2131: *ppExportTable = g_et_2131; return CUDA_SUCCESS;
            case GCL_RS_ET_DA91: *ppExportTable = NULL;      return CUDA_ERROR_NOT_FOUND;
            case GCL_RS_ET_6E16: *ppExportTable = g_et_6e16; return CUDA_SUCCESS;
            default:             *ppExportTable = g_et_misc; return CUDA_SUCCESS;
        }
    }
    if (ppExportTable) *ppExportTable = NULL;
    return CUDA_ERROR_NOT_FOUND;
}

/* ===== CUDA 12 Library / Kernel wrappers (forward to cuModule* / cuModuleGetFunction) ===== */
DLLEXPORT CUresult cuLibraryLoadData(CUmodule *lib, const void *code, void *jitOpts, void *jitVals, unsigned int nJit, void *libOpts, void *libVals, unsigned int nLib) {
    (void)jitOpts; (void)jitVals; (void)nJit; (void)libOpts; (void)libVals; (void)nLib;
    return cuModuleLoadData(lib, code);
}
DLLEXPORT CUresult cuLibraryUnload(CUmodule lib) { return cuModuleUnload(lib); }
DLLEXPORT CUresult cuLibraryGetKernel(CUfunction *pKernel, CUmodule lib, const char *name) {
    return cuModuleGetFunction(pKernel, lib, name);
}
DLLEXPORT CUresult cuLibraryGetModule(CUmodule *pMod, CUmodule lib) {
    if (!pMod || !lib) return CUDA_ERROR_INVALID_VALUE;
    *pMod = lib;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuKernelGetFunction(CUfunction *pFunc, CUfunction kernel) {
    if (!pFunc || !kernel) return CUDA_ERROR_INVALID_VALUE;
    *pFunc = kernel;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuFuncGetAttribute(int *pi, int attrib, CUfunction hfunc);
DLLEXPORT CUresult cuFuncSetAttribute(CUfunction hfunc, int attrib, int value);
DLLEXPORT CUresult cuFuncSetCacheConfig(CUfunction hfunc, int config);
DLLEXPORT CUresult cuKernelGetAttribute(int *pi, int attrib, CUfunction kernel, CUdevice dev) {
    (void)dev;
    return cuFuncGetAttribute(pi, attrib, kernel);
}
DLLEXPORT CUresult cuKernelSetAttribute(int attrib, int val, CUfunction kernel, CUdevice dev) {
    (void)dev;
    return cuFuncSetAttribute(kernel, attrib, val);
}
DLLEXPORT CUresult cuKernelSetCacheConfig(CUfunction kernel, int config, CUdevice dev) {
    (void)dev;
    return cuFuncSetCacheConfig(kernel, config);
}
DLLEXPORT CUresult cuModuleGetLoadingMode(int *mode) {
    if (mode) *mode = gcl_cuda_rs_mod_loading_mode(); /* CU_MODULE_LAZY_LOADING */
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxGetFlags(unsigned int *flags) {
    if (!flags) return CUDA_ERROR_INVALID_VALUE;
    if (gcl_cuda_rs_pctx_get_state(g_cur_dev, g_ndevs, flags, NULL) != CUDA_SUCCESS) *flags = 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxGetCacheConfig(int *cfg) {
    if (!cfg || !g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    *cfg = g_devs[g_cur_dev].cache_cfg;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxSetCacheConfig(int cfg) {
    if (!g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    g_devs[g_cur_dev].cache_cfg = cfg;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxGetSharedMemConfig(int *cfg) {
    if (!cfg || !g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    *cfg = g_devs[g_cur_dev].shmem_cfg;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxSetSharedMemConfig(int cfg) { (void)cfg; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuCtxGetStreamPriorityRange(int *least, int *greatest) {
    return (CUresult)gcl_cuda_rs_ctx_stream_priority_range(least, greatest);
}
DLLEXPORT CUresult cuDeviceGetLuid(char *luid, unsigned int *nodeMask, CUdevice dev) {
    if (!luid || !nodeMask || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    if (g_devs[dev].is_wddm && g_devs[dev].wddm_luid != 0ULL) {
        memcpy(luid, &g_devs[dev].wddm_luid, 8);
        *nodeMask = 1U;
        return CUDA_SUCCESS;
    }
    uint32_t bdf = (uint32_t)g_devs[dev].bdf;
    uint32_t domain = (bdf >> 16) & 0xFFFFU;
    uint32_t bus    = (bdf >> 8) & 0xFFU;
    uint32_t pdev   = (bdf >> 3) & 0x1FU;
    uint32_t pfn    = bdf & 0x7U;
    CUresult rc = (CUresult)gcl_cuda_rs_make_device_luid(domain, bus, pdev, pfn, (uint32_t)dev, (uint8_t *)luid);
    if (rc != CUDA_SUCCESS) return rc;
    *nodeMask = 1U;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetByPCIBusId(CUdevice *dev, const char *pciBusId) {
    if (!dev || !pciBusId || !g_ndevs) return CUDA_ERROR_INVALID_DEVICE;
    unsigned int d = 0, b = 0, dv = 0, fn = 0;
    int ok = 0;
    if (sscanf(pciBusId, "%x:%x:%x.%x", &d, &b, &dv, &fn) == 4) ok = 1;
    else if (sscanf(pciBusId, "%x:%x.%x", &b, &dv, &fn) == 3) { d = 0; ok = 1; }
    if (!ok) return CUDA_ERROR_INVALID_VALUE;
    if (d != 0) return CUDA_ERROR_INVALID_DEVICE;
    for (int i = 0; i < g_ndevs; i++) {
        unsigned int cb = (unsigned int)((g_devs[i].bdf >> 8) & 0xffU);
        unsigned int cd = (unsigned int)((g_devs[i].bdf >> 3) & 0x1fU);
        unsigned int cf = (unsigned int)(g_devs[i].bdf & 0x7U);
        if (cb == b && cd == dv && cf == fn) {
            *dev = i;
            NLOG("[nvcuda] cuDeviceGetByPCIBusId('%s') -> %d\n", pciBusId, i);
            return CUDA_SUCCESS;
        }
    }
    NLOG("[nvcuda] cuDeviceGetByPCIBusId('%s') -> NOT FOUND\n", pciBusId);
    return CUDA_ERROR_INVALID_DEVICE;
}
DLLEXPORT CUresult cuDeviceGetP2PAttribute(int *value, int attrib, CUdevice src, CUdevice dst) {
    if (!value || src < 0 || src >= g_ndevs || dst < 0 || dst >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    if (src != dst && g_devs[dst].bar1_pa != 0ULL) {
        gcl_ensure_bar1_win(dst);
    }
    gcl_rs_peer_caps_in inp = {
        src, dst, g_devs[dst].bar1_pa,
        g_devs[dst].bar1_mapped_base, g_devs[dst].bar1_mapped_bytes,
        gcl_peer_env_override()
    };
    CUresult r = (CUresult)gcl_cuda_rs_peer_get_attribute(&inp, attrib, value);
    if (r == CUDA_SUCCESS && attrib == 2 && *value && g_devs[src].boot0 && g_devs[dst].boot0 &&
        (!gcl_cuda_rs_peer_p2p_supported(g_devs[src].boot0) ||
         !gcl_cuda_rs_peer_p2p_supported(g_devs[dst].boot0))) {
        *value = 0;
    }
    return r;
}
DLLEXPORT CUresult cuMemHostAlloc(void **pp, size_t bytesize, unsigned int flags) {
    if (!pp || (flags & ~0x07U) != 0U) return CUDA_ERROR_INVALID_VALUE;
    CUresult r = cuMemAllocHost_v2(pp, bytesize);
    if (r == CUDA_SUCCESS && pp && *pp) {
        int cur = (g_cur_dev >= 0 && g_cur_dev < g_ndevs) ? g_cur_dev : 0;
        int is_wddm = (g_ndevs > 0 && g_devs[cur].is_wddm) ? 1 : 0;
        size_t alloc_sz = bytesize ? ((bytesize + 4095U) & ~(size_t)4095U) : 4096U;
        EnterCriticalSection(&g_cs);
        (void)gcl_host_pin_record_locked(*pp, bytesize ? bytesize : 4096U, alloc_sz, cur, flags, 1);
        LeaveCriticalSection(&g_cs);
        if ((flags & 0x03U /* PORTABLE or DEVICEMAP */) && bytesize && g_ndevs > 0) {
            CUresult pr = cuMemHostRegister_v2(*pp, bytesize, flags);
            if (pr != CUDA_SUCCESS) {
                /* Keep user-mode VirtualAlloc backing in g_host_pins if KMD PIN_UVA fails */
                NLOG("[nvcuda] cuMemHostAlloc(%zu, 0x%x): PIN_UVA fallback to VirtualAlloc host table (pr=%d)\n",
                     bytesize, flags, (int)pr);
            }
        }
    }
    if (getenv("GCL6_LOG_UVA")) {
        fprintf(stderr, "[UVA-HA] sz=%zu flags=0x%x -> %p rc=%d\n", bytesize, flags, pp ? *pp : NULL, (int)r);
        fflush(stderr);
    }
    return r;
}
typedef struct {
    void *host;
    size_t len;
    CUdeviceptr gpu_va;
    int dev;
    int used;
    unsigned int flags;
} gcl_uva_pin;
typedef char gcl_uva_pin_size_check[(sizeof(gcl_uva_pin) == 40) ? 1 : -1];
#define GCL_MAX_UVA_PINS 1024
static gcl_uva_pin g_uva[GCL_MAX_UVA_PINS];
static volatile LONG g_uva_hi_idx = 0;
static uint64_t g_uva_host_lo = UINT64_MAX;
static uint64_t g_uva_host_hi = 0ULL;
static uint64_t g_uva_port_gpu_lo = UINT64_MAX;
static uint64_t g_uva_port_gpu_hi = 0ULL;

static void gcl_uva_refresh_bounds_locked(void) {
    LONG hi = 0;
    uint64_t lo_va = UINT64_MAX, hi_va = 0ULL;
    uint64_t plo_va = UINT64_MAX, phi_va = 0ULL;
    (void)gcl_cuda_rs_uva_bounds(&lo_va, &hi_va, &plo_va, &phi_va);
    for (int i = 0; i < GCL_MAX_UVA_PINS; i++) {
        if (g_uva[i].used && g_uva[i].host && g_uva[i].len) hi = i + 1;
    }
    g_uva_host_lo = lo_va;
    g_uva_host_hi = hi_va;
    g_uva_port_gpu_lo = plo_va;
    g_uva_port_gpu_hi = phi_va;
    InterlockedExchange(&g_uva_hi_idx, hi);
}

static CUresult gcl_pin_uva_on_dev(int dev, void *p, size_t bytesize, unsigned int flags);
static int gcl_auto_translate_uva_buf(int dev, CUfunction fn, uint8_t *pbuf, size_t pbytes) {
    static int g_no_auto = -1;
    if (g_no_auto < 0) {
        const char *ev = getenv("GCL6_NO_AUTO_UVA_ARGS");
        g_no_auto = (ev && ev[0] && ev[0] != '0') ? 1 : 0;
    }
    if (g_no_auto || !fn || !pbuf || pbytes < 8U) return 0;
    LONG hi = InterlockedCompareExchange(&g_uva_hi_idx, 0, 0);
    if (hi <= 0 || !g_cs_init) return 0;
    uint64_t lo = g_uva_host_lo, hi_va = g_uva_host_hi;
    uint64_t plo = g_uva_port_gpu_lo, phi = g_uva_port_gpu_hi;
    if (lo >= hi_va && plo >= phi) return 0;
    gcl_kparam kp_arr[256];
    uint32_t nparams = 0U;
    if (gcl_cuda_rs_mod_func_get_params((uint64_t)(uintptr_t)fn, kp_arr, 256U, &nparams) != CUDA_SUCCESS || !nparams) return 0;
    if (nparams > 256U) nparams = 256U;
    int translated = 0;
    for (uint32_t k = 0; k < nparams; ++k) {
        const gcl_kparam *kp = &kp_arr[k];
        if (kp->sz < 8U) continue;
        uint32_t start = kp->off;
        uint32_t end = (uint32_t)kp->off + (uint32_t)kp->sz;
        if (kp->sz > 8U && (start & 7U) != 0U) continue;
        for (uint32_t off = start; off + 8U <= end && (size_t)off + 8U <= pbytes; off += 8U) {
            uint64_t raw = 0;
            memcpy(&raw, pbuf + off, 8);
            int in_host = (lo < hi_va && raw >= lo && raw < hi_va);
            int in_port_gpu = (plo < phi && raw >= plo && raw < phi);
            if (!in_host && !in_port_gpu) continue;
            uint64_t gpu_va = 0ULL;
            uint64_t target_host = 0ULL;
            void *need_host = NULL;
            size_t need_len = 0;
            unsigned int need_flags = 0;
            int already_dev = 0;
            EnterCriticalSection(&g_uva_cs);
            int hi_cur = (int)g_uva_hi_idx;
            {
                uint64_t tmp_hp = 0ULL;
                uint32_t tmp_fl = 0U;
                if (gcl_cuda_rs_uva_lookup_gpu(dev, raw, 1ULL, &tmp_hp, &tmp_fl)) {
                    already_dev = 1;
                }
            }
            if (!already_dev && in_host) {
                if (!gcl_cuda_rs_uva_lookup_host(dev, raw, 1ULL, &gpu_va, NULL)) {
                    uint64_t any_va = 0ULL, any_base = 0ULL;
                    if (gcl_cuda_rs_uva_lookup_host(-1, raw, 1ULL, &any_va, &any_base)) {
                        for (int i = 0; i < hi_cur; ++i) {
                            const gcl_uva_pin *e = &g_uva[i];
                            if (e->used && (e->flags & 1U) && (uint64_t)(uintptr_t)e->host == any_base) {
                                need_host = e->host;
                                need_len = e->len;
                                need_flags = e->flags;
                                target_host = raw;
                                break;
                            }
                        }
                    }
                }
            }
            if (!already_dev && !gpu_va && !need_host && in_port_gpu) {
                uint64_t hptr = 0ULL;
                uint32_t tfl = 0U;
                if (gcl_cuda_rs_uva_lookup_gpu(-1, raw, 1ULL, &hptr, &tfl) && (tfl & 1U)) {
                    target_host = hptr;
                    if (!gcl_cuda_rs_uva_lookup_host(dev, target_host, 1ULL, &gpu_va, NULL)) {
                        for (int i = 0; i < hi_cur; ++i) {
                            const gcl_uva_pin *e = &g_uva[i];
                            if (!e->used || !e->host || !(e->flags & 1U)) continue;
                            uint64_t b = (uint64_t)(uintptr_t)e->host;
                            if (target_host >= b && target_host - b < e->len) {
                                need_host = e->host;
                                need_len = e->len;
                                need_flags = e->flags;
                                break;
                            }
                        }
                    }
                }
            }
            LeaveCriticalSection(&g_uva_cs);
            if (!already_dev && !gpu_va && need_host && need_len) {
                if (gcl_pin_uva_on_dev(dev, need_host, need_len, need_flags) == CUDA_SUCCESS) {
                    EnterCriticalSection(&g_uva_cs);
                    (void)gcl_cuda_rs_uva_lookup_host(dev, target_host, 1ULL, &gpu_va, NULL);
                    LeaveCriticalSection(&g_uva_cs);
                }
            }
            if (gpu_va) {
                memcpy(pbuf + off, &gpu_va, 8);
                translated++;
            }
        }
    }
    return translated;
}
static int gcl_auto_translate_uva_params(int dev, CUfunction fn, GCL6_LAUNCH_EX *ex) {
    if (!ex || ex->param_bytes < 8U) return 0;
    size_t n = ex->param_bytes < sizeof(ex->params) ? ex->param_bytes : sizeof(ex->params);
    return gcl_auto_translate_uva_buf(dev, fn, ex->params, n);
}

static uint64_t find_uva_va(const void *p, size_t len, int dev) {
    if (!p || !len || !g_cs_init) return 0;
    uint64_t va = 0ULL;
    EnterCriticalSection(&g_uva_cs);
    if (!gcl_cuda_rs_uva_lookup_host(dev, (uint64_t)(uintptr_t)p, (uint64_t)len, &va, NULL)) {
        va = 0ULL;
    }
    LeaveCriticalSection(&g_uva_cs);
    return va;
}

static void *gcl_uva_for_device(CUdeviceptr va, size_t width, int dev) {
    if (!va || !g_cs_init) return NULL;
    uint64_t hp = 0ULL;
    EnterCriticalSection(&g_uva_cs);
    int found = gcl_cuda_rs_uva_lookup_gpu(dev, (uint64_t)va, (uint64_t)width, &hp, NULL);
    LeaveCriticalSection(&g_uva_cs);
    return found ? (void *)(uintptr_t)hp : NULL;
}
/* Optional diagnostic only. A 64-bit parameter can be a scalar.
 * Never rewrite arguments or dereference unknown GPU addresses. */
static void gcl_trace_args(int dev, CUstream stream, const char *name, const GCL6_LAUNCH_EX *ex) {
    static volatile LONG traced[GCL_MAX_DEVS];
    if (dev < 0 || dev >= g_ndevs || InterlockedIncrement(&traced[dev]) > 64) return;
    fprintf(stderr,"[arg] gpu=%d bus=%02x stream=%p owner=%d n=%u %s\n",dev,
        (unsigned)((g_devs[dev].bdf>>8)&255),stream,
        gcl_stream_dev(stream),ex->param_bytes,name);
    for (uint32_t off=0; off+8<=ex->param_bytes && off<256; off+=8) {
        uint64_t va;
        memcpy(&va,ex->params+off,8);
        if (va < 0x100000000ULL || va >= 0x1000000000000ULL) continue;
        fprintf(stderr,"[arg] gpu=%d off=%u va=%llx",dev,off,(unsigned long long)va);
        for (int j=0; j<g_ndevs; ++j) {
            void *host=gcl_uva_for_device(va,1,j);
            if (host) fprintf(stderr," uva%d=%p",j,host);
            else {
                uint64_t ofs=0;
                gcl_drv_buf *b=find_buf_dev(va,j,&ofs);
                if (b) fprintf(stderr," vram%d=%u+%llx",j,b->id,(unsigned long long)ofs);
            }
        }
        fprintf(stderr,"\n");
    }
    fflush(stderr);
}

static void *find_uva_host_ptr(CUdeviceptr gpu_va) {
    if (!gpu_va || !g_cs_init) return NULL;
    uint64_t hp = 0ULL;
    EnterCriticalSection(&g_uva_cs);
    if (gcl_cuda_rs_uva_lookup_gpu(-1, (uint64_t)gpu_va, 1ULL, &hp, NULL)) {
        LeaveCriticalSection(&g_uva_cs);
        return (void *)(uintptr_t)hp;
    }
    if (gcl_cuda_rs_uva_lookup_host(-1, (uint64_t)gpu_va, 1ULL, &hp, NULL)) {
        LeaveCriticalSection(&g_uva_cs);
        return (void *)(uintptr_t)gpu_va;
    }
    LeaveCriticalSection(&g_uva_cs);
    return NULL;
}

static uint64_t find_uva_any(const void *p, size_t len, int dev, void **out_host) {
    if (out_host) *out_host = (void *)p;
    if (!p || !g_cs_init) return 0ULL;
    uint64_t va = find_uva_va(p, len, dev);
    if (va) return va;
    uint64_t gp = (uint64_t)(uintptr_t)p;
    uint64_t hp = 0ULL;
    EnterCriticalSection(&g_uva_cs);
    int found_dev = (dev >= 0) ? gcl_cuda_rs_uva_lookup_gpu(dev, gp, (uint64_t)len, &hp, NULL) : 0;
    int found_any = found_dev ? 1 : gcl_cuda_rs_uva_lookup_gpu(-1, gp, (uint64_t)len, &hp, NULL);
    LeaveCriticalSection(&g_uva_cs);
    if (found_dev) {
        if (out_host) *out_host = (void *)(uintptr_t)hp;
        return gp;
    }
    if (found_any) {
        if (out_host) *out_host = (void *)(uintptr_t)hp;
        /* gp belongs to a different GPU's VA partition; never return another GPU's VA.
         * Return target dev's own UVA mapping for hp if present, else 0 so caller stages. */
        return (dev >= 0 && hp) ? find_uva_va((const void *)(uintptr_t)hp, len, dev) : 0ULL;
    }
    return 0ULL;
}

/* ===== CUDA Virtual Memory Management (VMM) API (universal 2 MiB granularity) ===== */
#define GCL_VMM_GRAN (2ULL * 1024ULL * 1024ULL)

DLLEXPORT CUresult cuMemGetAllocationGranularity(size_t *granularity, const void *prop, int option) {
    (void)prop;
    if (!granularity) return CUDA_ERROR_INVALID_VALUE;
    uint64_t g = gcl_cuda_rs_vmm_granularity((uint32_t)option);
    if (!g) return CUDA_ERROR_INVALID_VALUE;
    *granularity = (size_t)g;
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuMemAddressReserve(CUdeviceptr *ptr, size_t size, size_t alignment, CUdeviceptr addr, unsigned long long flags) {
    if (!ptr || !g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    if (gcl_cuda_rs_vmm_validate_reserve((uint64_t)size, (uint64_t)alignment, (uint64_t)addr, (uint64_t)flags) != CUDA_SUCCESS)
        return CUDA_ERROR_INVALID_VALUE;
    size_t asz = size;
    int dev = g_cur_dev;
    EnterCriticalSection(&g_cs);
    uint64_t rep[8] = {0};
    GCL6_REQ_PKT pkt = {0};
    uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_VMM_RESERVE_VA, (uint64_t)asz, 0,0,0,0,0 };
    DWORD ret = 0;
    pkt.hdr_ptr = (uint64_t)(uintptr_t)hdr; pkt.hdr_bytes = sizeof(hdr);
    pkt.rep_ptr = (uint64_t)(uintptr_t)rep; pkt.rep_bytes = sizeof(rep);
    if (!gcl_ioctl(g_devs[dev].h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL) || !rep[2] || !rep[3]) {
        LeaveCriticalSection(&g_cs);
        return CUDA_ERROR_OUT_OF_MEMORY;
    }
    int slot = -1;
    for (int i = 0; i < GCL_MAX_BUFS; i++) {
        if (!g_bufs[i].used) { slot = i; break; }
    }
    if (slot < 0 || gcl_cuda_rs_vmm_mgr_reserve_insert(dev, rep[2], (uint64_t)asz, (uint32_t)rep[3]) != CUDA_SUCCESS) {
        uint64_t fhdr[8] = { GCL6_MAGIC, GCL6_OP_VMM_FREE_VA, rep[2], (uint64_t)asz, 0,0,0,0 };
        uint64_t frep[8] = {0};
        pkt.hdr_ptr = (uint64_t)(uintptr_t)fhdr; pkt.rep_ptr = (uint64_t)(uintptr_t)frep;
        gcl_ioctl(g_devs[dev].h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL);
        LeaveCriticalSection(&g_cs);
        return CUDA_ERROR_OUT_OF_MEMORY;
    }
    g_bufs[slot] = (gcl_drv_buf){ (uint32_t)rep[3], rep[2], asz, dev, 1, 1 };
    gcl_buf_note_slot(slot);
    *ptr = (CUdeviceptr)rep[2];
    LeaveCriticalSection(&g_cs);
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuMemAddressFree(CUdeviceptr ptr, size_t size) {
    if (!ptr) return CUDA_SUCCESS;
    gcl_rs_vmm_reserve_free_info rinfo;
    memset(&rinfo, 0, sizeof(rinfo));
    if (!gcl_cuda_rs_vmm_mgr_begin_free_reserve((uint64_t)ptr, (uint64_t)size, &rinfo)) {
        return CUDA_ERROR_INVALID_VALUE;
    }
    EnterCriticalSection(&g_cs);
    int dev = rinfo.dev;
    size_t asz = (size_t)rinfo.size;
    uint64_t peer_mask = rinfo.peer_mapped_mask;
    for (int i = 0; i < GCL_MAX_BUFS; i++) {
        if (g_bufs[i].used && g_bufs[i].is_vmm && g_bufs[i].va == (uint64_t)ptr) {
            dev = g_bufs[i].dev;
            if (!asz) asz = g_bufs[i].len;
            peer_mask |= g_bufs[i].peer_mapped_mask;
            g_bufs[i].peer_mapped_mask = 0ULL;
            if (g_last_buf == &g_bufs[i]) g_last_buf = NULL;
            g_bufs[i].used = 0;
            g_bufs[i].is_vmm = 0;
            break;
        }
    }
    if (peer_mask) {
        for (int d = 0; d < g_ndevs && d < 64; d++) {
            if (peer_mask & (1ULL << d)) {
                gcl_peer_unmap_one(d, (uint64_t)ptr, asz, 0);
                InterlockedDecrement(&g_devs[dev].peer_imported_count);
            }
        }
    }
    if (g_devs[dev].nbatch) flush_dev_batch(dev);
    gcl_rs_vmm_phys_release_out rel;
    while (gcl_cuda_rs_vmm_mgr_unmap_next_in_range(dev, (uint64_t)ptr, (uint64_t)asz, &rel)) {
        if (rel.should_free) {
            drv_req(g_devs[rel.dev].h, GCL6_OP_VMM_FREE_PHYS, rel.drv_handle, 0, NULL, 0, NULL, NULL);
        }
    }
    drv_req(g_devs[dev].h, GCL6_OP_VMM_FREE_VA, (uint64_t)ptr, (uint64_t)asz, NULL, 0, NULL, NULL);
    LeaveCriticalSection(&g_cs);
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuMemCreate(uint64_t *handle, size_t size, const void *prop, unsigned long long flags) {
    (void)flags;
    if (!handle || !prop) return CUDA_ERROR_INVALID_VALUE;
    /* CUmemAllocationProp: +0x00 type(4), +0x04 reqHandleTypes(4), +0x08 loc.type(4), +0x0c loc.id(4) */
    const uint32_t *pp = (const uint32_t *)prop;
    int32_t dev = 0;
    CUresult vrc = (CUresult)gcl_cuda_rs_vmm_validate_create((uint64_t)size, pp[2], (int32_t)pp[3], g_ndevs, g_cur_dev, &dev);
    if (vrc != CUDA_SUCCESS) return vrc;
    if (!gcl_cuda_rs_vmm_mgr_has_phys_slot()) return CUDA_ERROR_OUT_OF_MEMORY;
    EnterCriticalSection(&g_cs);
    uint64_t rep[8] = {0};
    uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_VMM_ALLOC_PHYS, (uint64_t)size, 0,0,0,0,0 };
    GCL6_REQ_PKT pkt = {0};
    DWORD ret = 0;
    pkt.hdr_ptr = (uint64_t)(uintptr_t)hdr; pkt.hdr_bytes = sizeof(hdr);
    pkt.rep_ptr = (uint64_t)(uintptr_t)rep; pkt.rep_bytes = sizeof(rep);
    if (!gcl_ioctl(g_devs[dev].h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL) || !rep[2]) {
        LeaveCriticalSection(&g_cs);
        return CUDA_ERROR_OUT_OF_MEMORY;
    }
    g_devs[dev].vram_alloc_bytes += size;
    LeaveCriticalSection(&g_cs);
    CUresult rc = (CUresult)gcl_cuda_rs_vmm_mgr_create_phys(dev, rep[2], rep[3], (uint64_t)size, pp[0], pp[1], handle);
    if (rc != CUDA_SUCCESS) {
        EnterCriticalSection(&g_cs);
        g_devs[dev].vram_alloc_bytes -= size;
        drv_req(g_devs[dev].h, GCL6_OP_VMM_FREE_PHYS, rep[2], 0, NULL, 0, NULL, NULL);
        LeaveCriticalSection(&g_cs);
    }
    return rc;
}

DLLEXPORT CUresult cuMemRelease(uint64_t handle) {
    gcl_rs_vmm_phys_release_out rel;
    memset(&rel, 0, sizeof(rel));
    CUresult rc = (CUresult)gcl_cuda_rs_vmm_mgr_release_phys(handle, &rel);
    if (rc != CUDA_SUCCESS) return rc;
    if (rel.should_free) {
        EnterCriticalSection(&g_cs);
        drv_req(g_devs[rel.dev].h, GCL6_OP_VMM_FREE_PHYS, rel.drv_handle, 0, NULL, 0, NULL, NULL);
        LeaveCriticalSection(&g_cs);
    }
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuMemMap(CUdeviceptr ptr, size_t size, size_t offset, uint64_t handle, unsigned long long flags) {
    return (CUresult)gcl_cuda_rs_vmm_mgr_map((uint64_t)ptr, (uint64_t)size, (uint64_t)offset, handle, (uint64_t)flags);
}

/* The KMDF map operation installs RW pages only. Must not hold any Rust lock. */
static CUresult vmm_apply_step(const gcl_rs_vmm_update_step *step) {
    int dev = step->dev;
    gcl_drv_dev *dc = &g_devs[dev];
    uint64_t hdr[8] = {GCL6_MAGIC, GCL6_OP_VMM_UNMAP, step->va, step->size, 0, 0, 0, 0};
    uint64_t rep[8] = {0};
    GCL6_REQ_PKT pkt = {0};
    DWORD ret = 0;
    if (step->target_access) {
        hdr[1] = GCL6_OP_VMM_MAP;
        hdr[3] = step->phys_pa_off;
        hdr[4] = step->size;
    }
    pkt.hdr_ptr = (uint64_t)(uintptr_t)hdr; pkt.hdr_bytes = sizeof(hdr);
    pkt.rep_ptr = (uint64_t)(uintptr_t)rep; pkt.rep_bytes = sizeof(rep);
    EnterCriticalSection(&dc->dev_cs);
    CUresult rc = flush_dev_batch(dev);
    if (rc == CUDA_SUCCESS && dc->hw_pending) rc = sync_dev_hw(dev);
    if (rc == CUDA_SUCCESS) {
        if (!gcl_ioctl(dc->h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL) || !rep[2]) {
            rc = CUDA_ERROR_UNKNOWN;
        } else {
            dc->um_dirty = 1;
        }
    }
    LeaveCriticalSection(&dc->dev_cs);
    return rc;
}

/* Only complete contiguous mappings may be updated. Check every descriptor
   and the full interval before changing even one page. */
static CUresult vmm_update(CUdeviceptr ptr, size_t size, const void *desc, size_t count, int unmap) {
    uint64_t seen = 0ULL, rw = 0ULL;
    CUresult rc = (CUresult)gcl_cuda_rs_vmm_mgr_validate_update(
        (uint64_t)ptr, (uint64_t)size, (const gcl_rs_vmm_access_desc *)desc, count, g_ndevs, unmap, &seen, &rw);
    if (rc != CUDA_SUCCESS) return rc;
    if (unmap) {
        gcl_rs_vmm_reserve_free_info pinfo;
        while (gcl_cuda_rs_vmm_mgr_pop_peer_mask((uint64_t)ptr, (uint64_t)size, &pinfo)) {
            uint64_t pmask = pinfo.peer_mapped_mask;
            int owner_dev = pinfo.dev;
            EnterCriticalSection(&g_cs);
            for (int i = 0; i < GCL_MAX_BUFS; ++i) {
                gcl_drv_buf *buf = &g_bufs[i];
                if (buf->used && buf->is_vmm && buf->va == pinfo.va) {
                    pmask |= buf->peer_mapped_mask;
                    buf->peer_mapped_mask = 0ULL;
                    break;
                }
            }
            for (int d = 0; d < g_ndevs && d < 64; d++) {
                if (pmask & (1ULL << d)) {
                    gcl_peer_unmap_one(d, pinfo.va, (size_t)pinfo.size, 0);
                    InterlockedDecrement(&g_devs[owner_dev].peer_imported_count);
                }
            }
            LeaveCriticalSection(&g_cs);
        }
    }
    size_t cursor = 0U;
    gcl_rs_vmm_update_step step;
    while (gcl_cuda_rs_vmm_mgr_next_update_op((uint64_t)ptr, (uint64_t)size, seen, rw, unmap, &cursor, &step)) {
        if (step.needs_ioctl) {
            rc = vmm_apply_step(&step);
            if (rc != CUDA_SUCCESS) return rc;
        }
        gcl_rs_vmm_phys_release_out rel;
        memset(&rel, 0, sizeof(rel));
        (void)gcl_cuda_rs_vmm_mgr_commit_update_op(step.map_slot, step.target_access, unmap, &rel);
        if (unmap && rel.should_free) {
            EnterCriticalSection(&g_cs);
            drv_req(g_devs[rel.dev].h, GCL6_OP_VMM_FREE_PHYS, rel.drv_handle, 0, NULL, 0, NULL, NULL);
            LeaveCriticalSection(&g_cs);
        }
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemUnmap(CUdeviceptr ptr, size_t size) {
    CUresult vrc = (CUresult)gcl_cuda_rs_vmm_mgr_validate_unmap_range((uint64_t)ptr, (uint64_t)size);
    if (vrc != CUDA_SUCCESS) return vrc;
    return vmm_update(ptr, size, NULL, 0, 1);
}
DLLEXPORT CUresult cuMemSetAccess(CUdeviceptr ptr, size_t size, const void *desc, size_t count) {
    return vmm_update(ptr,size,desc,count,0);
}
DLLEXPORT CUresult cuMemGetAccess(unsigned long long *flags, const void *location, CUdeviceptr ptr) {
    if (!flags || !location || !ptr) return CUDA_ERROR_INVALID_VALUE;
    int loc[2];
    memcpy(loc,location,sizeof(loc));
    uint64_t out_fl = 0ULL;
    CUresult rc = (CUresult)gcl_cuda_rs_vmm_mgr_get_access((uint64_t)ptr, (uint32_t)loc[0], (int32_t)loc[1], g_ndevs, &out_fl);
    if (rc == CUDA_SUCCESS) *flags = (unsigned long long)out_fl;
    return rc;
}

DLLEXPORT CUresult cuMemRetainAllocationHandle(uint64_t *handle, void *addr) {
    if (!handle || !addr) return CUDA_ERROR_INVALID_VALUE;
    return (CUresult)gcl_cuda_rs_vmm_mgr_retain_handle((uint64_t)(uintptr_t)addr, handle);
}

DLLEXPORT CUresult cuMemGetAllocationPropertiesFromHandle(void *prop, uint64_t handle) {
    if (!prop || !handle) return CUDA_ERROR_INVALID_VALUE;
    gcl_rs_vmm_alloc_props_out ap;
    memset(&ap, 0, sizeof(ap));
    CUresult rc = (CUresult)gcl_cuda_rs_vmm_mgr_get_alloc_props(handle, &ap);
    if (rc != CUDA_SUCCESS) return rc;
    memset(prop, 0, 32);
    uint32_t *pp = (uint32_t *)prop;
    pp[0] = ap.alloc_type;
    pp[1] = ap.handle_types;
    pp[2] = ap.loc_type;
    pp[3] = ap.dev;
    return CUDA_SUCCESS;
}

static CUresult gcl_pin_uva_on_dev(int dev, void *p, size_t bytesize, unsigned int flags) {
    if (!p || !bytesize || !g_ndevs || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    uint64_t gpu_va = 0;
    uint64_t cached = ((flags & 0x08U) != 0) ? (1ULL << 63) : 0ULL;
    EnterCriticalSection(&g_cs);
    if (dev < 0 || dev >= g_ndevs || bytesize > UINTPTR_MAX - (uintptr_t)p) {
        LeaveCriticalSection(&g_cs);
        return CUDA_ERROR_INVALID_VALUE;
    }
    if (find_uva_va(p, bytesize, dev)) {
        /* cuMemAllocHost may already have pinned the rounded allocation. */
        for (int i = 0; i < GCL_MAX_UVA_PINS; ++i) {
            gcl_uva_pin *entry = &g_uva[i];
            if (entry->used && entry->dev == dev && entry->host == p && bytesize <= entry->len) {
                EnterCriticalSection(&g_uva_cs);
                entry->flags |= flags & 3U;
                (void)gcl_cuda_rs_uva_insert((uint32_t)i, entry->dev, (uint64_t)(uintptr_t)entry->host,
                                             (uint64_t)entry->len, (uint64_t)entry->gpu_va, entry->flags);
                gcl_uva_refresh_bounds_locked();
                LeaveCriticalSection(&g_uva_cs);
                break;
            }
        }
        LeaveCriticalSection(&g_cs);
        return CUDA_SUCCESS;
    }
    int slot = -1;
    for (int i = 0; i < GCL_MAX_UVA_PINS; i++) {
        if (!g_uva[i].used) { slot = i; break; }
    }
    if (slot < 0) { LeaveCriticalSection(&g_cs); return CUDA_ERROR_OUT_OF_MEMORY; }
    int rc = drv_req(g_devs[dev].h, GCL6_OP_PIN_UVA, (uint64_t)(uintptr_t)p, (uint64_t)bytesize | cached, NULL, 0, &gpu_va, NULL);
    if (rc != 0 || !gpu_va) {
        int is_hw_fault = 0;
        if (rc != 0) {
            uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_HW_STATUS, 0, 0, 0, 0, 0, 0 }, rep[8] = { 0 };
            GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
            DWORD r2 = 0;
            if (gcl_ioctl(g_devs[dev].h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &r2, NULL) &&
                (rep[2] & 1ULL) && (int32_t)(uint32_t)rep[3] == -110) {
                g_devs[dev].sticky_err = 719;
                is_hw_fault = 1;
            }
        }
        LeaveCriticalSection(&g_cs);
        fprintf(stderr, "[nvcuda] PIN_UVA fail p=%p len=%zu rc=%d%s\n", p, bytesize, rc, is_hw_fault ? " (HW_FAULT)" : "");
        fflush(stderr);
        return is_hw_fault ? (CUresult)719 : CUDA_ERROR_OUT_OF_MEMORY;
    }
    gcl_uva_pin new_pin = { p, bytesize, gpu_va, dev, 1, flags };
    EnterCriticalSection(&g_uva_cs);
    g_uva[slot] = new_pin;
    (void)gcl_cuda_rs_uva_insert((uint32_t)slot, dev, (uint64_t)(uintptr_t)p, (uint64_t)bytesize, gpu_va, flags);
    gcl_uva_refresh_bounds_locked();
    LeaveCriticalSection(&g_uva_cs);
    LeaveCriticalSection(&g_cs);
    if (getenv("GCL6_LOG_UVA")) {
        fprintf(stderr, "[UVA-REG] dev=%d slot=%d p=%p len=%zu flags=0x%x -> 0x%llx\n", dev, slot, p, bytesize, flags, (unsigned long long)gpu_va);
        fflush(stderr);
    }
    NLOG("[nvcuda] PIN_UVA ok p=%p len=%zu MiB -> 0x%llx\n",
         p, bytesize >> 20, (unsigned long long)gpu_va);
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuMemHostRegister_v2(void *p, size_t bytesize, unsigned int flags) {
    if (!p || !bytesize || !g_ndevs || g_cur_dev < 0 || g_cur_dev >= g_ndevs)
        return CUDA_ERROR_INVALID_VALUE;
    if ((flags & ~0x0FU) != 0U) return CUDA_ERROR_INVALID_VALUE;
    CUresult r = gcl_pin_uva_on_dev(g_cur_dev, p, bytesize, flags);
    if (r != CUDA_SUCCESS && g_devs[g_cur_dev].is_wddm) {
        ensure_cs();
        if (bytesize > UINTPTR_MAX - (uintptr_t)p) return CUDA_ERROR_INVALID_VALUE;
        size_t alloc_sz = (bytesize + 4095U) & ~(size_t)4095U;
        EnterCriticalSection(&g_cs);
        int slot = gcl_host_pin_record_locked(p, bytesize, alloc_sz, g_cur_dev, flags, 0);
        LeaveCriticalSection(&g_cs);
        return (slot >= 0) ? CUDA_SUCCESS : CUDA_ERROR_OUT_OF_MEMORY;
    }
    return r;
}
DLLEXPORT CUresult cuMemHostUnregister(void *p) {
    if (!p) return CUDA_SUCCESS;
    /* A portable allocation may have a separate mapping on every device.
     * Drain queued user-mode work before KMD waits on submitted work.
     * Never hold g_cs while acquiring a per-device submission lock. */
    ensure_cs();
    CUresult rc = flush_all_batches();
    if (rc != CUDA_SUCCESS) return rc;
    CUdeviceptr shadows[GCL_MAX_DEVS];
    memset(shadows, 0, sizeof(shadows));
    int had_caller_pin = 0;
    EnterCriticalSection(&g_cs);
    for (int i = 0; i < GCL_MAX_UVA_PINS; i++) {
        if (!g_uva[i].used || g_uva[i].host != p) continue;
        int dev = g_uva[i].dev;
        if (dev < 0 || dev >= g_ndevs ||
            drv_req(g_devs[dev].h, GCL6_OP_UNPIN_UVA, g_uva[i].gpu_va, 0, NULL, 0, NULL, NULL) != 0) {
            rc = CUDA_ERROR_UNKNOWN;
            continue; /* Leave this mapping registered for a retry. */
        }
        EnterCriticalSection(&g_uva_cs);
        g_uva[i].used = 0;
        (void)gcl_cuda_rs_uva_remove_slot((uint32_t)i);
        gcl_uva_refresh_bounds_locked();
        LeaveCriticalSection(&g_uva_cs);
    }
    if (rc == CUDA_SUCCESS) {
        for (int i = 0; i < GCL_MAX_HOST_PINS; i++) {
            if (g_host_pins[i].used && g_host_pins[i].host == p && !g_host_pins[i].is_valloc) {
                memcpy(shadows, g_host_pins[i].shadow_dptr, sizeof(shadows));
                g_host_pins[i].used = 0;
                had_caller_pin = 1;
                break;
            }
        }
    }
    LeaveCriticalSection(&g_cs);
    if (had_caller_pin) {
        gcl_host_pin_free_shadows(shadows);
    }
    return rc;
}
DLLEXPORT CUresult cuMemHostGetDevicePointer_v2(CUdeviceptr *pdptr, void *p, unsigned int flags) {
    if (!pdptr || !p || flags) return CUDA_ERROR_INVALID_VALUE;
    ensure_cs();
    EnterCriticalSection(&g_cs);
    uint64_t va = find_uva_va(p, 1, g_cur_dev);
    int in_any_kmd_uva = (va != 0ULL);
    /* Each device has its own page table. Lazily map the same host range
     * only when PORTABLE was requested. Keep the original base for unpin.
     * g_cs is recursive and serializes lookup against unregister. */
    if (!va) {
        for (int i = 0; i < GCL_MAX_UVA_PINS; ++i) {
            const gcl_uva_pin *entry = &g_uva[i];
            if (!entry->used ||
                (uintptr_t)p < (uintptr_t)entry->host ||
                (uintptr_t)p - (uintptr_t)entry->host >= entry->len) continue;
            in_any_kmd_uva = 1;
            if (!(entry->flags & 1U) || entry->dev == g_cur_dev) continue;
            CUresult mapped = cuMemHostRegister_v2(entry->host, entry->len, entry->flags);
            if (mapped != CUDA_SUCCESS) {
                LeaveCriticalSection(&g_cs);
                return mapped;
            }
            va = find_uva_va(p, 1, g_cur_dev);
            break;
        }
    }
    if (!va && !in_any_kmd_uva && g_cur_dev >= 0 && g_cur_dev < g_ndevs) {
        int slot = -1;
        size_t off = 0, req_len = 0, alloc_len = 0;
        void *base_host = NULL;
        CUdeviceptr existing = 0ULL;
        for (int i = 0; i < GCL_MAX_HOST_PINS; i++) {
            gcl_host_pin_entry *e = &g_host_pins[i];
            if (!e->used || !e->host) continue;
            if ((uintptr_t)p < (uintptr_t)e->host) continue;
            size_t delta = (uintptr_t)p - (uintptr_t)e->host;
            if (delta >= e->req_len) continue;
            if (e->owner_dev != g_cur_dev && !(e->flags & 1U /* PORTABLE */)) break;
            slot = i;
            off = delta;
            req_len = e->req_len;
            alloc_len = e->alloc_len ? e->alloc_len : ((e->req_len + 4095U) & ~(size_t)4095U);
            base_host = e->host;
            existing = e->shadow_dptr[g_cur_dev];
            break;
        }
        LeaveCriticalSection(&g_cs);
        if (slot < 0) return CUDA_ERROR_INVALID_VALUE;
        if (!existing) {
            CUdeviceptr s_dptr = 0ULL;
            CUresult ar = cuMemAlloc_v2(&s_dptr, alloc_len ? alloc_len : 4096U);
            if (ar != CUDA_SUCCESS) return ar;
            if (req_len > 0) (void)cuMemcpyHtoD_v2(s_dptr, base_host, req_len);
            EnterCriticalSection(&g_cs);
            if (g_host_pins[slot].used && g_host_pins[slot].host == base_host) {
                if (g_host_pins[slot].shadow_dptr[g_cur_dev] == 0ULL) {
                    g_host_pins[slot].shadow_dptr[g_cur_dev] = s_dptr;
                    existing = s_dptr;
                    s_dptr = 0ULL;
                } else {
                    existing = g_host_pins[slot].shadow_dptr[g_cur_dev];
                }
            }
            LeaveCriticalSection(&g_cs);
            if (s_dptr != 0ULL) (void)cuMemFree_v2(s_dptr);
            if (!existing) return CUDA_ERROR_INVALID_VALUE;
        }
        *pdptr = existing + (CUdeviceptr)off;
        return CUDA_SUCCESS;
    }
    LeaveCriticalSection(&g_cs);
    if (!va) return CUDA_ERROR_INVALID_VALUE;
    /* Return the actual mapped GPU VA for g_cur_dev so direct kernel args and indirect
     * device pointers (e.g., structs/cond_loop) read valid GPU VAs without faulting.
     * Cross-device PORTABLE GPU VAs are re-translated by gcl_auto_translate_uva_buf. */
    *pdptr = (CUdeviceptr)va;
    return CUDA_SUCCESS;
}
static CUresult gcl_resolve_host_args(int dev, CUfunction fn, GCL6_LAUNCH_EX *ex) {
    if (dev<0 || dev>=g_ndevs || dev!=g_cur_dev) return CUDA_ERROR_INVALID_DEVICE;
    if (!fn) return CUDA_ERROR_INVALID_HANDLE;
    gcl_kparam kp_arr[256];
    uint32_t nparams = 0U;
    if (gcl_cuda_rs_mod_func_get_params((uint64_t)(uintptr_t)fn, kp_arr, 256U, &nparams) != CUDA_SUCCESS) return CUDA_ERROR_INVALID_HANDLE;
    if (nparams > 256U) nparams = 256U;
    const char *fname = gcl_fn_name(fn);
    for (uint32_t k=0; k<nparams; ++k) {
        const gcl_kparam *a=&kp_arr[k];
        if (a->sz!=8 || !gcl_host_arg_selected(fname,a->ord)) continue;
        if ((size_t)a->off+8 > ex->param_bytes || (size_t)a->off+8 > sizeof(ex->params))
            return CUDA_ERROR_INVALID_VALUE;
        CUdeviceptr raw=0, mapped=0;
        memcpy(&raw,ex->params+a->off,8);
        if (!raw || raw < g_uva_host_lo || raw >= g_uva_host_hi ||
            find_buf_dev(raw,dev,NULL) || gcl_uva_for_device(raw,1,dev)) continue;
        EnterCriticalSection(&g_cs);
        int eligible=0;
        uint64_t any_va = 0ULL, any_base = 0ULL;
        EnterCriticalSection(&g_uva_cs);
        if (gcl_cuda_rs_uva_lookup_host(-1, (uint64_t)raw, 1ULL, &any_va, &any_base)) {
            for (int j=0; j<(int)g_uva_hi_idx; ++j) {
                const gcl_uva_pin *p=&g_uva[j];
                if (p->used && (p->flags&3U)==3U && (uint64_t)(uintptr_t)p->host == any_base) {
                    eligible=1;
                    break;
                }
            }
        }
        LeaveCriticalSection(&g_uva_cs);
        CUresult rc=eligible ? cuMemHostGetDevicePointer_v2(&mapped,(void *)(uintptr_t)raw,0) : CUDA_SUCCESS;
        if (eligible && rc == CUDA_SUCCESS) mapped = (CUdeviceptr)find_uva_va((void *)(uintptr_t)raw, 1, dev);
        LeaveCriticalSection(&g_cs);
        if (rc!=CUDA_SUCCESS) return rc;
        if (eligible && mapped) {
            memcpy(ex->params+a->off,&mapped,8);
            if (wf_on()) fprintf(stderr,"[host-arg] dev=%d ordinal=%u host=%llx va=%llx\n",
                dev,a->ord,(unsigned long long)raw,(unsigned long long)mapped);
        }
    }
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuMemGetAddressRange_v2(CUdeviceptr *pbase, size_t *psize, CUdeviceptr dptr) {
    uint64_t off = 0;
    gcl_drv_buf *b = find_buf_cur_first(dptr, &off);
    if (!b) return CUDA_ERROR_NOT_FOUND;
    if (pbase) *pbase = b->va;
    if (psize) *psize = b->len;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuFuncGetAttribute(int *pi, int attrib, CUfunction hfunc) {
    if (!pi || !hfunc) return CUDA_ERROR_INVALID_VALUE;
    return (CUresult)gcl_cuda_rs_mod_func_get_attr((uint64_t)(uintptr_t)hfunc, attrib, pi);
}
DLLEXPORT CUresult cuFuncSetAttribute(CUfunction hfunc, int attrib, int value) {
    if (!hfunc) return CUDA_ERROR_INVALID_VALUE;
    gcl_rs_func_info fi;
    CUresult frc = (CUresult)gcl_cuda_rs_mod_func_get_info((uint64_t)(uintptr_t)hfunc, &fi);
    if (frc != CUDA_SUCCESS) return frc;
    int dev = (fi.dev >= 0 && fi.dev < g_ndevs) ? fi.dev : 0;
    int max_opt = (g_devs[dev].max_smem_optin > 0) ? g_devs[dev].max_smem_optin : 65536;
    CUresult r = (CUresult)gcl_cuda_rs_mod_func_set_attr((uint64_t)(uintptr_t)hfunc, attrib, value, max_opt);
    if (r == CUDA_SUCCESS && attrib == 9 && qpc_prof_on()) InterlockedIncrement64(&g_qp_carve_cnt);
    return r;
}
DLLEXPORT CUresult cuFuncSetCacheConfig(CUfunction hfunc, int config) {
    if (!hfunc) return CUDA_ERROR_INVALID_VALUE;
    CUresult r = (CUresult)gcl_cuda_rs_mod_func_set_cache_cfg((uint64_t)(uintptr_t)hfunc, config);
    if (r == CUDA_SUCCESS && qpc_prof_on()) InterlockedIncrement64(&g_qp_ccfg_cnt);
    return r;
}
DLLEXPORT CUresult cuFuncSetSharedMemConfig(CUfunction hfunc, int config) {
    if (!hfunc) return CUDA_ERROR_INVALID_VALUE;
    return (CUresult)gcl_cuda_rs_mod_func_set_shmem_cfg((uint64_t)(uintptr_t)hfunc, config);
}
DLLEXPORT CUresult cuMemcpy(CUdeviceptr dst, CUdeviceptr src, size_t n) {
    uint64_t os = 0, od = 0;
    gcl_drv_buf *bs = find_buf_cur_first(src, &os);
    gcl_drv_buf *bd = find_buf_cur_first(dst, &od);
    if (bs && bd) return gcl_memcpy_peer_devs(dst, bd->dev, src, bs->dev, n);
    if (bd && !bs) return cuMemcpyHtoD_v2(dst, (const void *)(uintptr_t)src, n);
    if (bs && !bd) return cuMemcpyDtoH_v2((void *)(uintptr_t)dst, src, n);
    memcpy((void *)(uintptr_t)dst, (const void *)(uintptr_t)src, n);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemcpyAsync(CUdeviceptr dst, CUdeviceptr src, size_t n, CUstream st) {
    if (gcl_is_capturing(st)) {
        if (!n) return CUDA_SUCCESS;
        uint64_t os = 0, od = 0;
        gcl_drv_buf *bs = find_buf_cur_first(src, &os);
        gcl_drv_buf *bd = find_buf_cur_first(dst, &od);
        if (bs && bd) {
            if (bs->dev != bd->dev) return gcl_capture_peer(dst, bd->dev, src, bs->dev, n, st);
            gcl_capture_push_aux(1, 0, (uint64_t)dst, (uint64_t)src, n, bd->dev, st);
            return CUDA_SUCCESS;
        }
        if (bd && !bs) {
            return cuMemcpyHtoDAsync_v2(dst, (const void *)(uintptr_t)src, n, st);
        }
        if (bs && !bd) {
            gcl_capture_push_aux(2, 0, (uint64_t)dst, (uint64_t)src, n, bs->dev, st);
            return CUDA_SUCCESS;
        }
        memcpy((void *)(uintptr_t)dst, (const void *)(uintptr_t)src, n);
        return CUDA_SUCCESS;
    }
    (void)st;
    return cuMemcpy(dst, src, n);
}
DLLEXPORT CUresult cuPointerGetAttribute(void *data, int attrib, CUdeviceptr ptr) {
    if (!data) return CUDA_ERROR_INVALID_VALUE;
    uint64_t off = 0;
    gcl_drv_buf *b = find_buf_cur_first(ptr, &off);
    void *uh = b ? NULL : find_uva_host_ptr(ptr);
    switch (attrib) {
        case 2: /* MEMORY_TYPE: 2=DEVICE, 1=HOST */
            *(int *)data = b ? 2 : 1;
            break;
        case 3: /* DEVICE_POINTER */
            if (!b && uh) {
                uint64_t uva = find_uva_va(uh, 1, g_cur_dev);
                *(CUdeviceptr *)data = uva ? (CUdeviceptr)uva : ptr;
            } else {
                *(CUdeviceptr *)data = ptr;
            }
            break;
        case 4: /* HOST_POINTER */
            *(void **)data = b ? NULL : (uh ? uh : (void *)(uintptr_t)ptr);
            break;
        case 8: /* IS_MANAGED */
            *(int *)data = b && b->is_managed;
            break;
        case 9: /* DEVICE_ORDINAL */
            *(int *)data = b ? b->dev : g_cur_dev;
            break;
        default:
            *(uint64_t *)data = 0;
            break;
    }
    return CUDA_SUCCESS;
}

/* ===== basalt-inspired Memory Pools & Async Alloc ===== */
typedef void *CUmemoryPool;
typedef void *CUgraph;
typedef void *CUgraphExec;
typedef void *CUgraphNode;

typedef struct gcl_mem_pool {
    int dev;
    int reuse_off[3];
    uint64_t release_threshold;
    uint64_t reserved_cur;
    uint64_t reserved_high;
    uint64_t used_cur;
    uint64_t used_high;
    struct gcl_mem_pool *next;
} gcl_mem_pool;

static gcl_mem_pool g_default_pools[GCL_MAX_DEVS];
static gcl_mem_pool *g_cur_pools[GCL_MAX_DEVS];
static gcl_mem_pool *g_custom_pools;
static SRWLOCK pool_lock = SRWLOCK_INIT;

/* Caller holds pool_lock. Never dereference a caller-provided handle directly. */
static gcl_mem_pool *pool_lookup(CUmemoryPool pool) {
    for (int i = 0; i < g_ndevs; ++i)
        if (pool == &g_default_pools[i]) return &g_default_pools[i];
    for (gcl_mem_pool *p = g_custom_pools; p; p = p->next)
        if (pool == p) return p;
    return NULL;
}
static int pool_owner(CUmemoryPool pool) {
    AcquireSRWLockShared(&pool_lock);
    gcl_mem_pool *p = pool_lookup(pool);
    int dev = p ? p->dev : -1;
    ReleaseSRWLockShared(&pool_lock);
    return dev;
}
static CUresult pool_get(CUmemoryPool *out, int dev, int current) {
    if (!out || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    AcquireSRWLockExclusive(&pool_lock);
    g_default_pools[dev].dev = dev;
    *out = current && g_cur_pools[dev] ? g_cur_pools[dev] : &g_default_pools[dev];
    ReleaseSRWLockExclusive(&pool_lock);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetDefaultMemPool(CUmemoryPool *out, CUdevice dev) {
    return pool_get(out, dev, 0);
}
DLLEXPORT CUresult cuDeviceGetMemPool(CUmemoryPool *out, CUdevice dev) {
    return pool_get(out, dev, 1);
}
DLLEXPORT CUresult cuDeviceSetMemPool(CUdevice dev, CUmemoryPool pool) {
    AcquireSRWLockExclusive(&pool_lock);
    gcl_mem_pool *p = pool_lookup(pool);
    int ok = p && p->dev == dev;
    if (ok) g_cur_pools[dev] = p;
    ReleaseSRWLockExclusive(&pool_lock);
    return ok ? CUDA_SUCCESS : CUDA_ERROR_INVALID_VALUE;
}
DLLEXPORT CUresult cuMemPoolCreate(CUmemoryPool *out, const void *props) {
    /* CUmemPoolProps prefix: allocation type, handles, CUmemLocation. */
    int v[4];
    if (!out || !props) return CUDA_ERROR_INVALID_VALUE;
    memcpy(v, props, sizeof(v));
    if (v[0] != 1 || v[2] != 1 || v[3] < 0 || v[3] >= g_ndevs)
        return CUDA_ERROR_INVALID_VALUE;
    if (v[1]) return CUDA_ERROR_NOT_SUPPORTED;
    gcl_mem_pool *p = (gcl_mem_pool *)calloc(1, sizeof(*p));
    if (!p) return CUDA_ERROR_OUT_OF_MEMORY;
    p->dev = v[3];
    AcquireSRWLockExclusive(&pool_lock);
    p->next = g_custom_pools;
    g_custom_pools = p;
    *out = p;
    ReleaseSRWLockExclusive(&pool_lock);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemPoolDestroy(CUmemoryPool pool) {
    AcquireSRWLockExclusive(&pool_lock);
    gcl_mem_pool **it = &g_custom_pools;
    while (*it && *it != pool) it = &(*it)->next;
    gcl_mem_pool *p = *it;
    if (p) {
        *it = p->next;
        if (g_cur_pools[p->dev] == p) g_cur_pools[p->dev] = NULL;
    }
    ReleaseSRWLockExclusive(&pool_lock);
    if (!p) return CUDA_ERROR_INVALID_VALUE;
    free(p);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemPoolTrimTo(CUmemoryPool pool, size_t minBytesToKeep) {
    (void)minBytesToKeep;
    return pool_owner(pool) < 0 ? CUDA_ERROR_INVALID_VALUE : CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemPoolSetAttribute(CUmemoryPool pool, int attr, void *value) {
    if (!value) return CUDA_ERROR_INVALID_VALUE;
    AcquireSRWLockExclusive(&pool_lock);
    gcl_mem_pool *p = pool_lookup(pool);
    CUresult rc = CUDA_ERROR_INVALID_VALUE;
    if (p) {
        if (attr >= 1 && attr <= 3) {
            int v;
            memcpy(&v, value, sizeof(v));
            if (v == 0 || v == 1) { p->reuse_off[attr-1] = !v; rc = CUDA_SUCCESS; }
        } else if (attr == 4) {
            memcpy(&p->release_threshold, value, sizeof(uint64_t));
            rc = CUDA_SUCCESS;
        } else if (attr == 6 || attr == 8) {
            uint64_t v;
            memcpy(&v, value, sizeof(v));
            if (!v) {
                if (gcl_cuda_rs_mempool_reset_high((gcl_rs_mempool_stats *)&p->reserved_cur, attr))
                    rc = CUDA_SUCCESS;
            }
        }
    }
    ReleaseSRWLockExclusive(&pool_lock);
    return rc;
}
DLLEXPORT CUresult cuMemPoolGetAttribute(CUmemoryPool pool, int attr, void *value) {
    if (!value || attr < 1 || attr > 8) return CUDA_ERROR_INVALID_VALUE;
    AcquireSRWLockShared(&pool_lock);
    gcl_mem_pool *p = pool_lookup(pool);
    int ok = p != NULL;
    if (p && attr <= 3) {
        int v = !p->reuse_off[attr-1];
        memcpy(value, &v, sizeof(v));
    } else if (p) {
        uint64_t v = 0;
        if (attr == 4) v = p->release_threshold;
        else if (attr == 5) v = p->reserved_cur;
        else if (attr == 6) v = p->reserved_high;
        else if (attr == 7) v = p->used_cur;
        else if (attr == 8) v = p->used_high;
        memcpy(value, &v, sizeof(v));
    }
    ReleaseSRWLockShared(&pool_lock);
    return ok ? CUDA_SUCCESS : CUDA_ERROR_INVALID_VALUE;
}
static void gcl_pool_account_alloc(gcl_mem_pool *p, uint64_t bytes) {
    if (!p || !bytes) return;
    AcquireSRWLockExclusive(&pool_lock);
    if (pool_lookup(p)) {
        gcl_cuda_rs_mempool_on_alloc((gcl_rs_mempool_stats *)&p->reserved_cur, bytes);
    }
    ReleaseSRWLockExclusive(&pool_lock);
}
static void gcl_pool_account_free(void *pool, uint64_t bytes) {
    if (!pool || !bytes) return;
    AcquireSRWLockExclusive(&pool_lock);
    gcl_mem_pool *p = pool_lookup((CUmemoryPool)pool);
    if (p) {
        gcl_cuda_rs_mempool_on_free((gcl_rs_mempool_stats *)&p->reserved_cur, bytes);
    }
    ReleaseSRWLockExclusive(&pool_lock);
}
DLLEXPORT CUresult cuMemAllocFromPoolAsync(CUdeviceptr *dptr, size_t bytesize, CUmemoryPool pool, CUstream hStream) {
    (void)hStream;
    int owner = pool_owner(pool);
    if (owner < 0) return CUDA_ERROR_INVALID_VALUE;
    int saved = g_cur_dev;
    g_cur_dev = owner;
    CUresult rc = cuMemAlloc_v2(dptr, bytesize);
    g_cur_dev = saved;
    if (rc == CUDA_SUCCESS && dptr && *dptr) {
        size_t acct = 0;
        EnterCriticalSection(&g_cs);
        uint64_t off = 0;
        gcl_drv_buf *b = find_buf_dev(*dptr, owner, &off);
        if (b && off == 0) {
            b->pool = pool;
            acct = b->len;
        }
        LeaveCriticalSection(&g_cs);
        if (acct) gcl_pool_account_alloc((gcl_mem_pool *)pool, (uint64_t)acct);
    }
    return rc;
}
DLLEXPORT CUresult cuMemAllocAsync(CUdeviceptr *dptr, size_t bytesize, CUstream hStream) {
    int dev = gcl_stream_dev(hStream);
    CUmemoryPool pool = NULL;
    if (pool_get(&pool, dev, 1) == CUDA_SUCCESS && pool) {
        return cuMemAllocFromPoolAsync(dptr, bytesize, pool, hStream);
    }
    return cuMemAlloc_v2(dptr, bytesize);
}
DLLEXPORT CUresult cuMemFreeAsync(CUdeviceptr dptr, CUstream hStream) {
    (void)hStream;
    return cuMemFree_v2(dptr);
}

/* ===== basalt-inspired CUDA Graphs (coalesced single-GPFIFO batch replay) ===== */
#define GCL_MAX_GRAPH_NODES 4096
#define GCL_GNODE_MAGIC 0x474E4F44U
typedef struct {
    uint32_t magic;
    uint32_t idx;
    void *graph;
} gcl_gnode_ref;
typedef struct {
    volatile LONG refcnt;
    gcl_gnode_ref refs[GCL_MAX_GRAPH_NODES];
} gcl_graph_meta;
typedef struct {
    uint8_t kind; /* 0=kernel, 1=D2D, 2=D2H, 3=H2D, 4=MEMSET_D8, 5=HOST_FUNC (uc=1:stream cb), 6=EMPTY, 7=MEMSET_D16, 8=MEMSET_D32, 9=EVENT_RECORD, 10=EVENT_WAIT, 14=MEMCPY_2D, 15=PEER (sp/dp are device IDs), 16=BATCH_MEM_OP, 17=PEER_3D */
    uint8_t uc;
    uint8_t flags;     /* bit 0: owned heap buffer at src (free on destroy/overwrite) */
    uint8_t orig_kind; /* non-zero if fused/elided from original aux kind (1, 2 or 14) */
    uint32_t val32;
    uint64_t dst;
    uint64_t src;
    size_t len;
    uint32_t sp, dp, w, h;
} gcl_graph_aux;
static CUresult gcl_peer3d(const void *p, CUstream stream, int capture);
#define GCL_AUX_FLAG_OWNED_SRC 0x01U
#define GCL_EDGE_LIMIT (4U * GCL_MAX_GRAPH_NODES)
typedef struct {
    volatile LONG refcnt;
    uint64_t handle;
    uint32_t ctype;
    uint32_t size;
    CUgraph bodies[64];
    CUgraphExec body_exec[64];
} gcl_cond_node;
typedef struct gcl_graph_s {
    uint32_t edge_count, explicit_order;
    uint32_t edges[GCL_EDGE_LIMIT];
    int dev;
    uint32_t count;
    uint64_t peer_write_dev_mask;
    uint32_t cond_h_cnt;
    uint32_t cond_h_slot[64];
    gcl_graph_meta *meta;
    CUfunction node_fn[GCL_MAX_GRAPH_NODES];
    unsigned int node_dyn_shmem[GCL_MAX_GRAPH_NODES];
    void *(*node_param_ptrs)[64];
    uint32_t node_seg_start[GCL_MAX_GRAPH_NODES];
    uint8_t node_stream[GCL_MAX_GRAPH_NODES];
    int32_t node_max_xdep[GCL_MAX_GRAPH_NODES];
    uint8_t disabled[GCL_MAX_GRAPH_NODES];
    uint8_t seg_dirty[GCL_MAX_GRAPH_NODES];
    gcl_graph_aux aux[GCL_MAX_GRAPH_NODES];
    uint32_t seg_handle[GCL_MAX_GRAPH_NODES];
    uint32_t seg_len[GCL_MAX_GRAPH_NODES];
    uint64_t seg_start_qmd_va[GCL_MAX_GRAPH_NODES];
    uint64_t seg_dag_push_va[GCL_MAX_GRAPH_NODES];
    uint32_t seg_dag_push_words[GCL_MAX_GRAPH_NODES];
    uint32_t seg_last_tag[GCL_MAX_GRAPH_NODES];
    uint64_t seg_last_epoch[GCL_MAX_GRAPH_NODES];
    GCL6_LAUNCH_EX *nodes;
} gcl_graph;

/* Mutable captures/clones must accept further nodes. An instantiated
 * executable has immutable topology, including across exec updates.
 * Keep node data and parameter scratch in the same allocation. */
static gcl_graph *gcl_graph_storage(const gcl_graph *src, int executable) {
    uint32_t used = src ? src->count : 0U;
    if (used > GCL_MAX_GRAPH_NODES) return NULL;
    uint32_t capacity = executable ? used : GCL_MAX_GRAPH_NODES;
    size_t bytes = sizeof(gcl_graph) + (size_t)capacity *
        (sizeof(GCL6_LAUNCH_EX) + 64U * sizeof(void *));
    gcl_graph *g = (gcl_graph *)calloc(1, bytes);
    if (!g) return NULL;
    if (src) *g = *src;
    g->nodes = (GCL6_LAUNCH_EX *)(g + 1);
    g->node_param_ptrs = (void *(*)[64])(g->nodes + capacity);
    if (used) memcpy(g->nodes, src->nodes, (size_t)used * sizeof(*g->nodes));
    return g;
}

/* The command builder consumes nodes in insertion order. Do not silently
 * accept a dependency requiring the opposite order. Keys are sorted by
 * destination, then source. Indices survive cloning and instantiation. */
static int gcl_edge_ref(gcl_graph *g, CUgraphNode h) {
    if (!g || !g->meta || !h) return -1;
    return (int)gcl_cuda_rs_graph_validate_node_ref(g, g->meta->refs, g->count, h);
}
static CUresult gcl_edge_data(const void *p, size_t n) {
    /* CUgraphEdgeData is eight bytes; only full dependencies are supported. */
    if (n > GCL_EDGE_LIMIT) return CUDA_ERROR_INVALID_VALUE;
    if (p) for (size_t i = 0; i < n * 8; ++i)
        if (((const uint8_t *)p)[i]) return CUDA_ERROR_NOT_SUPPORTED;
    return CUDA_SUCCESS;
}
static CUresult gcl_check_parents(gcl_graph *g, const CUgraphNode *deps, size_t n) {
    if (!g || !g->meta || n > g->count || (n && !deps)) return CUDA_ERROR_INVALID_VALUE;
    if (g->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    if (!n) return CUDA_SUCCESS;
    /* Reserve two implicit predecessors per future capture node. */
    if (g->edge_count + n + 2 * (GCL_MAX_GRAPH_NODES - g->count - 1) > GCL_EDGE_LIMIT)
        return CUDA_ERROR_OUT_OF_MEMORY;
    uint8_t seen[GCL_MAX_GRAPH_NODES] = {0};
    for (size_t i = 0; i < n; ++i) {
        int src = gcl_edge_ref(g, deps[i]);
        if (src < 0 || seen[src]) return CUDA_ERROR_INVALID_VALUE;
        seen[src] = 1;
    }
    return CUDA_SUCCESS;
}
static void gcl_record_parents(gcl_graph *g, uint32_t idx, const CUgraphNode *deps, size_t n) {
    if (!n) return;
    uint32_t stack_buf[64];
    uint32_t *delta = (n <= 64U) ? stack_buf : (uint32_t *)malloc(n * sizeof(*delta));
    if (!delta) return;
    for (size_t i = 0; i < n; ++i) delta[i] = (idx << 16) | ((gcl_gnode_ref *)deps[i])->idx;
    (void)gcl_cuda_rs_graph_edge_add_sorted(g->edges, GCL_EDGE_LIMIT, &g->edge_count, delta, n);
    if (delta != stack_buf) free(delta);
    g->explicit_order = 1;
}
static void gcl_capture_parents(gcl_graph *g, uint32_t dst, int32_t a, int32_t b) {
    uint32_t delta[2];
    size_t n = 0;
    if (a >= 0 && a != b && (uint32_t)a < dst) delta[n++] = (dst << 16) | (uint32_t)a;
    if (b >= 0 && (uint32_t)b < dst) delta[n++] = (dst << 16) | (uint32_t)b;
    if (n) (void)gcl_cuda_rs_graph_edge_add_sorted(g->edges, GCL_EDGE_LIMIT, &g->edge_count, delta, n);
}


static __declspec(thread) gcl_graph *g_cap_graph = NULL;
static __declspec(thread) int g_cap_owns_graph = 0;

DLLEXPORT CUresult cuGraphDestroy(CUgraph hGraph);
DLLEXPORT CUresult cuGraphExecDestroy(CUgraphExec hGraphExec);
DLLEXPORT CUresult cuGraphClone(CUgraph *phGraphClone, CUgraph originalGraph);
static void gcl_aux_free_owned(gcl_graph_aux *a) {
    if (!a) return;
    gcl_rs_graph_aux_release_plan plan;
    if (!gcl_cuda_rs_graph_aux_release_plan(a->kind, a->flags, a->src, a->dst, &plan)) return;
    if (plan.action == GCL_RS_AUX_REL_COND_DECREF) {
        gcl_cond_node *cn = (gcl_cond_node *)(uintptr_t)a->src;
        if (InterlockedDecrement(&cn->refcnt) == 0) {
            for (uint32_t k = 0; k < cn->size && k < 64U; k++) {
                if (cn->body_exec[k]) { cuGraphExecDestroy(cn->body_exec[k]); cn->body_exec[k] = NULL; }
                if (cn->bodies[k]) { cuGraphDestroy(cn->bodies[k]); cn->bodies[k] = NULL; }
            }
            free(cn);
        }
    } else if (plan.action == GCL_RS_AUX_REL_CHILD_GRAPH) {
        if (plan.destroy_src_exec && a->src) {
            cuGraphExecDestroy((CUgraphExec)(uintptr_t)a->src);
        }
        if (plan.destroy_dst_graph && a->dst) {
            cuGraphDestroy((CUgraph)(uintptr_t)a->dst);
        }
    } else if (plan.action == GCL_RS_AUX_REL_FREE_SRC) {
        if (a->src) free((void *)(uintptr_t)a->src);
    }
    if (plan.clear_src) a->src = 0ULL;
    if (plan.clear_dst) a->dst = 0ULL;
    a->flags = plan.new_flags;
}
static int gcl_aux_dup_src(gcl_graph_aux *dst, const gcl_graph_aux *src) {
    *dst = *src;
    gcl_rs_graph_aux_clone_plan plan;
    if (!gcl_cuda_rs_graph_clone_aux_flags(src->kind, src->flags, src->src, src->dst, (uint64_t)src->len, src->w, src->h, &plan)) {
        dst->src = 0ULL;
        dst->flags &= (uint8_t)~GCL_AUX_FLAG_OWNED_SRC;
        return -1;
    }
    if (plan.overflow) {
        dst->src = 0ULL;
        dst->flags = plan.new_flags;
        return -1;
    }
    if (plan.action == GCL_RS_AUX_CLONE_COND_INCREF) {
        gcl_cond_node *cn = (gcl_cond_node *)(uintptr_t)src->src;
        InterlockedIncrement(&cn->refcnt);
        dst->flags = plan.new_flags;
        return 0;
    }
    if (plan.action == GCL_RS_AUX_CLONE_CHILD_GRAPH) {
        if (plan.zero_dst_src) dst->src = 0ULL;
        dst->flags = plan.new_flags;
        if (plan.clone_dst_graph && src->dst) {
            CUgraph cloned = NULL;
            if (cuGraphClone(&cloned, (CUgraph)(uintptr_t)src->dst) != CUDA_SUCCESS) {
                dst->dst = 0ULL;
                return -1;
            }
            dst->dst = (uint64_t)(uintptr_t)cloned;
        }
        return 0;
    }
    if (plan.action == GCL_RS_AUX_CLONE_DEEP_COPY_SRC) {
        size_t bytes = (size_t)plan.copy_bytes;
        void *copy = malloc(bytes);
        if (!copy) {
            dst->src = 0ULL;
            dst->flags &= (uint8_t)~GCL_AUX_FLAG_OWNED_SRC;
            return -1;
        }
        memcpy(copy, (const void *)(uintptr_t)src->src, bytes);
        dst->src = (uint64_t)(uintptr_t)copy;
        dst->flags = plan.new_flags;
        return 0;
    }
    if (plan.zero_dst_src) dst->src = 0ULL;
    dst->flags = plan.new_flags;
    return 0;
}

static void gcl_graph_free_aux_owned(gcl_graph *g) {
    if (!g) return;
    for (uint32_t i = 0; i < g->count; i++) gcl_aux_free_owned(&g->aux[i]);
}

static int gcl_exec_invalidate_seg(gcl_graph *ex, uint32_t idx) {
    if (!ex || idx >= ex->count) return -1;
    uint32_t ss = ex->node_seg_start[idx];
    if (ss != 0xFFFFFFFFU && ss < ex->count) {
        if (ex->seg_handle[ss] && ex->dev >= 0 && ex->dev < g_ndevs) {
            if (drv_req(g_devs[ex->dev].h, GCL6_OP_GRAPH_DESTROY, (uint64_t)ex->seg_handle[ss], 0, NULL, 0, NULL, NULL)) return -1;
        }
        uint32_t slen = ex->seg_len[ss];
        ex->seg_handle[ss] = 0U;
        ex->seg_len[ss] = 0U;
        ex->seg_dirty[ss] = 0U;
        for (uint32_t k = 0; k < slen && ss + k < ex->count; k++) {
            uint32_t ni = ss + k;
            ex->node_seg_start[ni] = 0xFFFFFFFFU;
            if (ex->aux[ni].orig_kind != 0U) {
                ex->aux[ni].kind = ex->aux[ni].orig_kind;
                ex->aux[ni].orig_kind = 0U;
            }
        }
    }
    return 0;
}

static void gcl_cap_record_stream_node(uint32_t idx, CUstream hStream) {
    uint8_t si = gcl_cap_track_stream(hStream);
    if (idx < 4096) g_cap_node_sidx[idx] = si;
    g_cap_graph->node_seg_start[idx] = 0xFFFFFFFFU;
    gcl_capture_parents(g_cap_graph, idx, g_cap_stream_last[si], g_cap_stream_xdep[si]);
    g_cap_graph->node_stream[idx] = si;
    g_cap_graph->node_max_xdep[idx] = g_cap_stream_xdep[si];
    g_cap_stream_last[si] = (int32_t)idx;
    g_cap_stream_xdep[si] = -1;
}

static int gcl_graph_alloc_slot(gcl_graph *g, uint32_t *out_idx) {
    gcl_rs_graph_slot_alloc_plan plan;
    if (!gcl_cuda_rs_graph_alloc_slot_plan(g != NULL ? 1 : 0, g ? g->count : 0U, GCL_MAX_GRAPH_NODES, &plan) || !plan.ok) {
        return 0;
    }
    g->count = plan.new_count;
    if (out_idx) *out_idx = plan.slot_idx;
    return 1;
}

static void gcl_capture_push(const GCL6_LAUNCH_EX *ex, CUfunction fn, unsigned int dyn_shmem, int dev, CUstream hStream) {
    uint32_t idx = 0U;
    if (!gcl_graph_alloc_slot(g_cap_graph, &idx)) return;
    g_cap_graph->dev = dev;
    memset(&g_cap_graph->aux[idx], 0, sizeof(g_cap_graph->aux[idx]));
    g_cap_graph->nodes[idx] = *ex;
    g_cap_graph->node_fn[idx] = fn;
    g_cap_graph->node_dyn_shmem[idx] = dyn_shmem;
    gcl_cap_record_stream_node(idx, hStream);
    if (g_cap_graph->meta) {
        g_cap_graph->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g_cap_graph };
    }
}
static void gcl_capture_push_ext(const GCL6_LAUNCH_EX *ex, CUfunction fn, unsigned int dyn_shmem, int dev, CUstream hStream, uint8_t *blob, uint32_t blob_len) {
    uint32_t idx = 0U;
    if (!gcl_graph_alloc_slot(g_cap_graph, &idx)) { free(blob); return; }
    g_cap_graph->dev = dev;
    memset(&g_cap_graph->aux[idx], 0, sizeof(g_cap_graph->aux[idx]));
    g_cap_graph->aux[idx].kind = 19;
    g_cap_graph->aux[idx].flags = GCL_AUX_FLAG_OWNED_SRC;
    g_cap_graph->aux[idx].src = (uint64_t)(uintptr_t)blob;
    g_cap_graph->aux[idx].len = blob_len;
    g_cap_graph->nodes[idx] = *ex;
    g_cap_graph->node_fn[idx] = fn;
    g_cap_graph->node_dyn_shmem[idx] = dyn_shmem;
    gcl_cap_record_stream_node(idx, hStream);
    if (g_cap_graph->meta) {
        g_cap_graph->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g_cap_graph };
    }
}
static void gcl_capture_push_aux(uint8_t kind, uint8_t uc, uint64_t dst, uint64_t src, size_t len, int dev, CUstream hStream) {
    uint32_t idx = 0U;
    if (!gcl_graph_alloc_slot(g_cap_graph, &idx)) return;
    g_cap_graph->dev = dev;
    gcl_graph_aux *a = &g_cap_graph->aux[idx];
    memset(a, 0, sizeof(*a));
    a->kind = kind; a->uc = uc; a->dst = dst; a->src = src; a->len = len;
    gcl_cap_record_stream_node(idx, hStream);
    if (g_cap_graph->meta) {
        g_cap_graph->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g_cap_graph };
    }
}
static int gcl_capture_push_ext_event(uint8_t kind, CUevent hEvent, int dev, CUstream hStream, uint32_t *out_idx) {
    if (!g_cap_graph || g_cap_graph->count >= GCL_MAX_GRAPH_NODES) return 0;
    uint32_t idx = g_cap_graph->count;
    gcl_capture_push_aux(kind, 0, (uint64_t)(uintptr_t)hEvent, 0, 0, dev, hStream);
    if (out_idx) *out_idx = idx;
    return 1;
}
/* Peer virtual addresses may overlap. Never lower this node to a local
 * copy kernel, and keep the graph on its original execution device. */
static CUresult gcl_capture_peer(CUdeviceptr d, int dst, CUdeviceptr s, int src, size_t n, CUstream stream) {
    if (!n) return CUDA_SUCCESS;
    if (src < 0 || src >= g_ndevs || dst < 0 || dst >= g_ndevs) return CUDA_ERROR_INVALID_DEVICE;
    if (!g_cap_graph || g_cap_graph->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    uint32_t idx = g_cap_graph->count;
    gcl_capture_push_aux(15, 0, d, s, n, g_cap_graph->dev, stream);
    g_cap_graph->aux[idx].sp = (uint32_t)src;
    g_cap_graph->aux[idx].dp = (uint32_t)dst;
    return CUDA_SUCCESS;
}
static void gcl_capture_push_aux32(uint8_t kind, uint32_t val32, uint64_t dst, uint64_t src, size_t len, int dev, CUstream hStream) {
    uint32_t idx = 0U;
    if (!gcl_graph_alloc_slot(g_cap_graph, &idx)) return;
    g_cap_graph->dev = dev;
    gcl_graph_aux *a = &g_cap_graph->aux[idx];
    memset(a, 0, sizeof(*a));
    a->kind = kind; a->uc = (uint8_t)val32; a->val32 = val32; a->dst = dst; a->src = src; a->len = len;
    gcl_cap_record_stream_node(idx, hStream);
    if (g_cap_graph->meta) {
        g_cap_graph->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g_cap_graph };
    }
}
static void gcl_capture_push_memset2d(uint8_t kind, uint32_t val32, uint64_t dst, size_t pitch, size_t width, size_t height, int dev, CUstream hStream) {
    uint32_t idx = 0U;
    if (!gcl_graph_alloc_slot(g_cap_graph, &idx)) return;
    g_cap_graph->dev = dev;
    gcl_graph_aux *a = &g_cap_graph->aux[idx];
    memset(a, 0, sizeof(*a));
    a->kind = kind; a->uc = (uint8_t)val32; a->val32 = val32; a->dst = dst;
    a->len = width * height; a->sp = (uint32_t)pitch; a->dp = (uint32_t)pitch;
    a->w = (uint32_t)width; a->h = (uint32_t)height;
    gcl_cap_record_stream_node(idx, hStream);
    if (g_cap_graph->meta) {
        g_cap_graph->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g_cap_graph };
    }
}
/* Pinned input belongs to the caller. A graph may be replayed after its
 * contents change. Keep the pitch and pointer, never take ownership. */
static int gcl_graph_pinned_src(uint64_t src, size_t pitch, size_t w, size_t h, int dev) {
    if (!src || !w || !h || (h > 1 && (pitch < w || pitch > (SIZE_MAX-w)/(h-1)))) return 0;
    size_t span = (h-1)*pitch+w;
    if (span > UINTPTR_MAX-src) return 0;
    if (!g_cs_init) return 0;
    EnterCriticalSection(&g_cs);
    int pinned = find_uva_va((const void *)(uintptr_t)src,span,dev) != 0;
    LeaveCriticalSection(&g_cs);
    return pinned;
}
static CUresult gcl_capture_push_h2d_snapshot(uint64_t dst, const void *src, size_t len, int dev, CUstream hStream) {
    if (!g_cap_graph || g_cap_graph->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    uint64_t src_val = (uint64_t)(uintptr_t)src;
    uint8_t flags = 0U;
    if (src && len > 0 && len <= (64ULL * 1024ULL * 1024ULL) &&
        !gcl_graph_pinned_src(src_val, len, len, 1, dev)) {
        void *snap = malloc(len);
        if (!snap) return CUDA_ERROR_OUT_OF_MEMORY;
        memcpy(snap, src, len);
        src_val = (uint64_t)(uintptr_t)snap;
        flags = GCL_AUX_FLAG_OWNED_SRC;
    }
    uint32_t idx = g_cap_graph->count;
    gcl_capture_push_aux(3, 0, dst, src_val, len, dev, hStream);
    g_cap_graph->aux[idx].flags = flags;
    return CUDA_SUCCESS;
}

/* A replay segment keeps its own DAG semaphore in the final reply word.
 * An identical descriptor must neither trigger an upload nor clear a
 * pending update from a different node in the same segment. */
static void gcl_replace_launch(gcl_graph *g, uint32_t idx, const GCL6_LAUNCH_EX *src) {
    GCL6_LAUNCH_EX *dst = &g->nodes[idx];
    uint32_t seg = g->node_seg_start[idx];
    const size_t bytes = offsetof(GCL6_LAUNCH_EX, rep[3]);
    if (seg != 0xFFFFFFFFU && !g->seg_dirty[seg]) {
        if (memcmp(dst, src, bytes) == 0) return;
        g->seg_dirty[seg] = 1;
    }
    if (dst != src) memcpy(dst, src, bytes);
}

static CUresult gcl_apply_kernel_node_params(gcl_graph *g, uint32_t idx, const void *nodeParams, int is_v2) {
    if (!g || idx >= g->count || !nodeParams) { NLOG("[cond] akp bad arg g=%p idx=%u/%u p=%p\n", g, idx, g ? g->count : 0, nodeParams); return CUDA_ERROR_INVALID_VALUE; }
    if (g->aux[idx].kind || g->aux[idx].orig_kind) { NLOG("[cond] akp bad kind=%u orig=%u\n", g->aux[idx].kind, g->aux[idx].orig_kind); return CUDA_ERROR_INVALID_VALUE; }
    struct {
        CUfunction func;
        unsigned int gridDimX, gridDimY, gridDimZ;
        unsigned int blockDimX, blockDimY, blockDimZ;
        unsigned int sharedMemBytes;
        void **kernelParams;
        void **extra;
        CUfunction kern;
        CUcontext ctx;
    } const *p = nodeParams;
    CUfunction target = p->func ? p->func : p->kern; (void)is_v2;
    if (!target) { NLOG("[cond] akp null target v2=%d func=%p kern=%p\n", is_v2, p->func, p->kern); return CUDA_ERROR_INVALID_VALUE; }
    uint64_t fh = (uint64_t)(uintptr_t)target;
    gcl_rs_func_info fn;
    CUresult frc = (CUresult)gcl_cuda_rs_mod_func_get_info(fh, &fn);
    if (frc != CUDA_SUCCESS) { NLOG("[cond] akp bad func=%p rc=%d\n", target, (int)frc); return frc; }
    int dev = (g->dev >= 0 && g->dev < g_ndevs) ? g->dev : ((g_cur_dev >= 0 && g_cur_dev < g_ndevs) ? g_cur_dev : fn.dev);
    if (dev < 0 || dev >= g_ndevs) dev = 0;
    CUresult lrc = ensure_prog_loaded_dev(target, dev);
    if (lrc != CUDA_SUCCESS) { NLOG("[cond] akp load fail rc=%d\n", (int)lrc); return lrc; }
    uint32_t pid_dev = 0U;
    (void)gcl_cuda_rs_mod_func_get_loaded_dev(fh, dev, &pid_dev, NULL, NULL);
    gcl_kparam kp[256];
    if (fn.nparams > 0U) {
        uint32_t np = 0U;
        (void)gcl_cuda_rs_mod_func_get_params(fh, kp, 256U, &np);
    }
    /* akp ok */
    GCL6_LAUNCH_EX tmp;
    memset(&tmp, 0, sizeof(tmp));
    tmp.magic = GCL6_MAGIC;
    tmp.grid[0] = p->gridDimX; tmp.grid[1] = p->gridDimY; tmp.grid[2] = p->gridDimZ;
    tmp.block[0] = p->blockDimX; tmp.block[1] = p->blockDimY; tmp.block[2] = p->blockDimZ;
    tmp.shared_bytes = fn.shmem + p->sharedMemBytes;
    tmp.regs = gcl_pack_launch_regs(&fn, tmp.shared_bytes);
    tmp.lmem_bytes = fn.lmem;
    tmp.prog_id = pid_dev;
    tmp.param_bytes = fn.param_bytes;
    gcl_cuda_rs_pack_launch_params(tmp.params, sizeof(tmp.params), kp, fn.nparams,
                                   (const void *const *)p->kernelParams, (const void *const *)p->extra, &tmp.param_bytes);
    gcl_auto_translate_uva_params(dev, target, &tmp);
    gcl_replace_launch(g, idx, &tmp);
    g->node_fn[idx] = target;
    g->node_dyn_shmem[idx] = p->sharedMemBytes;
    g->aux[idx].kind = 0;
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuGraphCreate(CUgraph *phGraph, unsigned int flags) {
    (void)flags;
    if (!phGraph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = gcl_graph_storage(NULL, 0);
    if (!g) return CUDA_ERROR_OUT_OF_MEMORY;
    g->meta = (gcl_graph_meta *)calloc(1, sizeof(*g->meta));
    if (!g->meta) { free(g); return CUDA_ERROR_OUT_OF_MEMORY; }
    g->meta->refcnt = 1;
    memset(g->node_seg_start, 0xFF, sizeof(g->node_seg_start));
    g->dev = g_cur_dev;
    *phGraph = g;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphDestroy(CUgraph hGraph) {
    if (!hGraph) return CUDA_SUCCESS;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (g->meta) {
        for (uint32_t i = 0; i < g->count; i++) {
            if (g->meta->refs[i].graph == g) g->meta->refs[i].graph = NULL;
        }
        if (InterlockedDecrement(&g->meta->refcnt) == 0) free(g->meta);
    }
    gcl_graph_free_aux_owned(g);
    free(g);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphAddEmptyNode(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps) {
    CUresult edge_rc = gcl_check_parents((gcl_graph *)hGraph, deps, ndeps);
    if (edge_rc != CUDA_SUCCESS) return edge_rc;
    if (!hGraph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (g->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    uint32_t idx = g->count++;
    g->aux[idx].kind = 6;
    g->node_seg_start[idx] = 0xFFFFFFFFU;
    gcl_record_parents(g, idx, deps, ndeps);
    g->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g };
    if (phGraphNode) *phGraphNode = (CUgraphNode)&g->meta->refs[idx];
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphAddHostNode(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps, const void *nodeParams) {
    CUresult edge_rc = gcl_check_parents((gcl_graph *)hGraph, deps, ndeps);
    if (edge_rc != CUDA_SUCCESS) return edge_rc;
    if (!hGraph || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (g->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    const struct { void *fn; void *userData; } *p = nodeParams;
    uint32_t idx = g->count++;
    g->aux[idx].kind = 5;
    g->aux[idx].dst = (uint64_t)(uintptr_t)p->fn;
    g->aux[idx].src = (uint64_t)(uintptr_t)p->userData;
    g->node_seg_start[idx] = 0xFFFFFFFFU;
    gcl_record_parents(g, idx, deps, ndeps);
    g->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g };
    if (phGraphNode) *phGraphNode = (CUgraphNode)&g->meta->refs[idx];
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphAddKernelNode(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps, const void *nodeParams) {
    CUresult edge_rc = gcl_check_parents((gcl_graph *)hGraph, deps, ndeps);
    if (edge_rc != CUDA_SUCCESS) { NLOG("[cond] k1 check_parents rc=%d g=%p ndeps=%zu\n", (int)edge_rc, hGraph, ndeps); return edge_rc; }
    if (!hGraph || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (g->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    uint32_t idx = g->count++;
    g->node_seg_start[idx] = 0xFFFFFFFFU;
    CUresult r = gcl_apply_kernel_node_params(g, idx, nodeParams, 0);
    if (r != CUDA_SUCCESS) { g->count--; return r; }
    gcl_rs_func_info kfi;
    if (gcl_cuda_rs_mod_func_get_info((uint64_t)(uintptr_t)g->node_fn[idx], &kfi) == CUDA_SUCCESS) {
        g->dev = kfi.dev;
    }
    gcl_record_parents(g, idx, deps, ndeps);
    g->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g };
    if (phGraphNode) *phGraphNode = (CUgraphNode)&g->meta->refs[idx];
    return CUDA_SUCCESS;
}
/* Keep one driver-owned, registered readback slot per device. It is
 * never exposed to callers. Graph execution owns dev_cs until the
 * completion semaphore is observed and the result has been copied. */
#define GCL_GRAPH_READ_MAX 65536U
static int gcl_graph_read_slot(int dev) {
    if (dev != g_cur_dev) return 0;
    gcl_drv_dev *dc = &g_devs[dev];
    EnterCriticalSection(&g_cs);
    if (!dc->graph_read_host) {
        void *mem = NULL;
        if (cuMemAllocHost_v2(&mem, GCL_GRAPH_READ_MAX) == CUDA_SUCCESS) {
            uint64_t va = find_uva_va(mem, GCL_GRAPH_READ_MAX, dev);
            if (va) {
                dc->graph_read_host = (uint8_t *)mem;
                dc->graph_read_va = va;
            } else {
                _aligned_free(mem); /* registration failed */
            }
        }
    }
    int ok = dc->graph_read_va != 0;
    LeaveCriticalSection(&g_cs);
    return ok;
}
static void gcl_graph_fuse_read(gcl_graph *g) {
    if (g->count < 2 || g->count > 2048U || getenv("GCL6_NO_GRAPH_READ")) return;
    uint32_t last = g->count - 1;
    gcl_graph_aux *a = &g->aux[last];
    if (a->kind != 2 || !a->dst || !a->len || a->len > GCL_GRAPH_READ_MAX ||
        g->disabled[last] || !gcl_cuda_rs_copy_sass_supported(g_devs[g->dev].boot0)) return;
    for (uint32_t j=0; j<last; ++j)
        if (g->disabled[j] || g->aux[j].kind || g->node_stream[j] != g->node_stream[last]) return;
    uint64_t off = 0;
    gcl_drv_buf *b = find_buf_dev(a->src, g->dev, &off);
    if (!b || off > b->len || a->len > b->len-off || !gcl_graph_read_slot(g->dev)) return;
    GCL6_LAUNCH_EX *nx = &g->nodes[last];
    uint32_t width = (uint32_t)a->len;
    uint64_t bits = a->src | g_devs[g->dev].graph_read_va | width;
    uint32_t vec = (bits & 15U) == 0 ? width/16 : ((bits & 3U) == 0 ? width/4 : width);
    memset(nx,0,sizeof(*nx));
    nx->magic=GCL6_MAGIC;
    nx->grid[0]=(vec+255U)/256U; nx->grid[1]=nx->grid[2]=1U;
    nx->block[0]=256U; nx->block[1]=nx->block[2]=1U;
    nx->prog_id=0xFFFFU; nx->param_bytes=20U;
    memcpy(nx->params,&a->src,8);
    memcpy(nx->params+8,&g_devs[g->dev].graph_read_va,8);
    if ((bits & 15U) == 0) {
        memcpy(nx->params+16,&vec,4);
    } else {
        /* One byte-exact row. Never widen a tail into the next allocation. */
        uint32_t rows=1;
        nx->prog_id=0xFFFEU; nx->param_bytes=32U;
        memcpy(nx->params+16,&width,4);
        memcpy(nx->params+20,&width,4);
        memcpy(nx->params+24,&width,4);
        memcpy(nx->params+28,&rows,4);
    }
    a->orig_kind=2;
    a->kind=0;
}
/* Restore software dispatch for a run with no prebuilt segment.
 * Keep private copies of owned host buffers, never alias src->aux. */
static void gcl_graph_restore_node(gcl_graph *g, uint32_t i, const gcl_graph *src) {
    gcl_graph_aux *a = &g->aux[i];
    if (a->orig_kind) {
        a->kind = a->orig_kind;
        a->orig_kind = 0;
    }
    if (src) g->nodes[i] = src->nodes[i];
    else g->nodes[i].rep[3] = 0;
}
DLLEXPORT CUresult cuGraphInstantiate(CUgraphExec *phGraphExec, CUgraph hGraph, unsigned long long flags) {
    (void)flags;
    if (!phGraphExec || !hGraph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *src = (gcl_graph *)hGraph;
    gcl_graph *ex = gcl_graph_storage(src, 1);
    if (!ex) return CUDA_ERROR_OUT_OF_MEMORY;
    if (ex->meta) InterlockedIncrement(&ex->meta->refcnt);
    for (uint32_t i = 0; i < ex->count; i++) {
        if (gcl_aux_dup_src(&ex->aux[i], &src->aux[i]) != 0) {
            for (uint32_t j = 0; j < i; j++) gcl_aux_free_owned(&ex->aux[j]);
            if (ex->meta && InterlockedDecrement(&ex->meta->refcnt) == 0) free(ex->meta);
            free(ex);
            return CUDA_ERROR_OUT_OF_MEMORY;
        }
    }
    memset(ex->seg_handle, 0, sizeof(ex->seg_handle));
    memset(ex->seg_len, 0, sizeof(ex->seg_len));
    memset(ex->seg_dirty, 0, sizeof(ex->seg_dirty));
    memset(ex->seg_start_qmd_va, 0, sizeof(ex->seg_start_qmd_va));
    memset(ex->seg_dag_push_va, 0, sizeof(ex->seg_dag_push_va));
    memset(ex->seg_dag_push_words, 0, sizeof(ex->seg_dag_push_words));
    memset(ex->node_seg_start, 0xFF, sizeof(ex->node_seg_start));
    if (ex->count > 0U && ex->edge_count > 0U) {
        uint32_t topo_stack[256];
        uint32_t *topo_ord = (ex->count <= 256U) ? topo_stack : (uint32_t *)malloc((size_t)ex->count * sizeof(uint32_t));
        gcl_rs_graph_topo_res tres;
        memset(&tres, 0, sizeof(tres));
        int topo_ok = topo_ord && gcl_cuda_rs_graph_topo_sort(
            ex->count, ex->edges, (size_t)ex->edge_count, topo_ord, (size_t)ex->count, NULL, 0U, &tres) && tres.status == 0U;
        if (topo_ord && topo_ord != topo_stack) free(topo_ord);
        if (!topo_ok) {
            gcl_graph_free_aux_owned(ex);
            if (ex->meta && InterlockedDecrement(&ex->meta->refcnt) == 0) free(ex->meta);
            free(ex);
            return CUDA_ERROR_INVALID_VALUE;
        }
    }
    gcl_rs_graph_inst_in gi_in;
    gcl_rs_graph_inst_out gi_out;
    gi_in.node_count = ex->count;
    gi_in.dev = ex->dev;
    gi_in.ndevs = g_ndevs;
    gi_in.flags = 0U;
    if (ex->dev >= 0 && ex->dev < g_ndevs && g_devs[ex->dev].hw_ready) gi_in.flags |= GCL_RS_GRAPH_INST_HW_READY;
    if (getenv("GCL6_NO_VRAM_GRAPH")) gi_in.flags |= GCL_RS_GRAPH_INST_NO_VRAM_GRAPH;
    if (ex->explicit_order) gi_in.flags |= GCL_RS_GRAPH_INST_EXPLICIT_ORDER;
    if (getenv("GCL6_NO_DAG")) gi_in.flags |= GCL_RS_GRAPH_INST_NO_DAG;
    if (getenv("GCL6_NO_GRAPH_READ")) gi_in.flags |= GCL_RS_GRAPH_INST_NO_GRAPH_READ;
    if (gcl_env_flags() & GCL_ENV_NO_PEER_BAR1) gi_in.flags |= GCL_RS_GRAPH_INST_NO_PEER_BAR1;
    memset(&gi_out, 0, sizeof(gi_out));
    gcl_cuda_rs_graph_plan_instantiate(&gi_in, &gi_out);
    if (gi_out.build_vram_segments) {
        gcl_drv_dev *dc = &g_devs[ex->dev];
        if (gi_out.try_fuse_tail_read) gcl_graph_fuse_read(ex);
        /* Fuse 16-byte-aligned same-device D2D aux nodes directly into the VRAM graph! */
        for (uint32_t i = 0; i < ex->count; i++) {
            if (ex->aux[i].kind == 1) {
                uint64_t so = 0, doff = 0;
                gcl_drv_buf *bs = find_buf_dev(ex->aux[i].src, ex->dev, &so);
                gcl_drv_buf *bd = find_buf_dev(ex->aux[i].dst, ex->dev, &doff);
                gcl_rs_fuse_plan fp;
                if (bs && bd && bs->dev == ex->dev && bd->dev == ex->dev &&
                    (gcl_cuda_rs_fuse_d2d_1d(ex->aux[i].src, ex->aux[i].dst, (uint64_t)ex->aux[i].len, &fp) ||
                     (ex->aux[i].len > 0 && ex->aux[i].len <= 0xFFFFFFFFULL &&
                      gcl_cuda_rs_fuse_d2d_2d(ex->aux[i].src, ex->aux[i].dst, (uint32_t)ex->aux[i].len, (uint32_t)ex->aux[i].len, (uint32_t)ex->aux[i].len, 1U, &fp)))) {
                    ex->aux[i].orig_kind = 1;
                    if (fp.action == 1U) {
                        ex->aux[i].kind = 6;
                    } else {
                        GCL6_LAUNCH_EX *nx = &ex->nodes[i];
                        memset(nx, 0, sizeof(*nx));
                        nx->magic = GCL6_MAGIC;
                        nx->grid[0] = fp.grid_x; nx->grid[1] = 1U; nx->grid[2] = 1U;
                        nx->block[0] = fp.block_x; nx->block[1] = 1U; nx->block[2] = 1U;
                        nx->prog_id = fp.prog_id;
                        nx->param_bytes = fp.param_bytes;
                        memcpy(nx->params, fp.params, fp.param_bytes);
                        ex->aux[i].kind = 0;
                    }
                }
            } else if (ex->aux[i].kind == 15 && gi_out.allow_peer_bar1_fuse) {
                int sdev = (int)ex->aux[i].sp, ddev = (int)ex->aux[i].dp;
                uint64_t so = 0, doff = 0;
                gcl_drv_buf *bs = find_buf_dev(ex->aux[i].src, sdev, &so);
                gcl_drv_buf *bd = find_buf_dev(ex->aux[i].dst, ddev, &doff);
                uint64_t peer_src_va = 0ULL, peer_dst_va = 0ULL;
                int can_fuse = 0;
                if (bs && bd && sdev != ddev && ex->aux[i].len >= 16 &&
                    ((ex->aux[i].src | ex->aux[i].dst | ex->aux[i].len) & 15) == 0) {
                    if (sdev == ex->dev) {
                        int bd_pinned = ((bd->peer_mapped_mask & (1ULL << sdev)) != 0ULL) ||
                                        (g_devs[ddev].vram_bytes > 0ULL && g_devs[ddev].bar1_mapped_bytes >= g_devs[ddev].vram_bytes);
                        peer_src_va = ex->aux[i].src;
                        peer_dst_va = bd_pinned ? gcl_resolve_peer_bar1_va(sdev, ddev, bd, doff, ex->aux[i].dst, ex->aux[i].len, 0) : 0ULL;
                        can_fuse = (peer_dst_va != 0ULL);
                    } else if (ddev == ex->dev) {
                        int bs_pinned = ((bs->peer_mapped_mask & (1ULL << ddev)) != 0ULL) ||
                                        (g_devs[sdev].vram_bytes > 0ULL && g_devs[sdev].bar1_mapped_bytes >= g_devs[sdev].vram_bytes);
                        peer_src_va = bs_pinned ? gcl_resolve_peer_bar1_va(ddev, sdev, bs, so, ex->aux[i].src, ex->aux[i].len, 0) : 0ULL;
                        peer_dst_va = ex->aux[i].dst;
                        can_fuse = (peer_src_va != 0ULL);
                    }
                    if (can_fuse) {
                        gcl_rs_fuse_plan fp;
                        if (gcl_cuda_rs_fuse_d2d_1d(peer_src_va, peer_dst_va, (uint64_t)ex->aux[i].len, &fp)) {
                            ex->aux[i].orig_kind = 15;
                            ex->peer_write_dev_mask |= (1ULL << ddev);
                            NLOG("[nvcuda] peer-fused %d->%d exdev=%d act=%u pid=0x%x g=%u b=%u src=0x%llx dst=0x%llx len=%zu\n",
                                 sdev, ddev, ex->dev, fp.action, fp.prog_id, fp.grid_x, fp.block_x,
                                 (unsigned long long)peer_src_va, (unsigned long long)peer_dst_va, ex->aux[i].len);
                            if (fp.action == 1U) {
                                ex->aux[i].kind = 6;
                            } else {
                                GCL6_LAUNCH_EX *nx = &ex->nodes[i];
                                memset(nx, 0, sizeof(*nx));
                                nx->magic = GCL6_MAGIC;
                                nx->grid[0] = fp.grid_x; nx->grid[1] = 1U; nx->grid[2] = 1U;
                                nx->block[0] = fp.block_x; nx->block[1] = 1U; nx->block[2] = 1U;
                                nx->prog_id = fp.prog_id;
                                nx->param_bytes = fp.param_bytes;
                                memcpy(nx->params, fp.params, fp.param_bytes);
                                ex->aux[i].kind = 0;
                            }
                        }
                    }
                }
                if (ex->aux[i].kind == 15) {
                    static volatile LONG fmiss = 0;
                    if (InterlockedIncrement(&fmiss) <= 4) {
                        NLOG("[nvcuda] peer-fuse-miss: sdev=%d ddev=%d exdev=%d len=%zu src=0x%llx dst=0x%llx bs=%d bd=%d pm=0x%llx pva=0x%llx pa=0x%llx bar1=[0x%llx..+0x%llx]\n",
                             sdev, ddev, ex->dev, ex->aux[i].len,
                             (unsigned long long)ex->aux[i].src, (unsigned long long)ex->aux[i].dst,
                             bs ? 1 : 0, bd ? 1 : 0, bd ? (unsigned long long)bd->peer_mapped_mask : 0ULL,
                             (unsigned long long)peer_dst_va, bd ? (unsigned long long)bd->vram_pa : 0ULL,
                             (ddev >= 0 && ddev < g_ndevs) ? (unsigned long long)g_devs[ddev].bar1_mapped_base : 0ULL,
                             (ddev >= 0 && ddev < g_ndevs) ? (unsigned long long)g_devs[ddev].bar1_mapped_bytes : 0ULL);
                    }
                }
            } else if (ex->aux[i].kind == 14 && ex->aux[i].uc == 0x22) {
                uint64_t so = 0, doff = 0;
                gcl_drv_buf *bs = find_buf_dev(ex->aux[i].src, ex->dev, &so);
                gcl_drv_buf *bd = find_buf_dev(ex->aux[i].dst, ex->dev, &doff);
                gcl_rs_fuse_plan fp;
                if (bs && bd && bs->dev == ex->dev && bd->dev == ex->dev &&
                    gcl_cuda_rs_fuse_d2d_2d(ex->aux[i].src, ex->aux[i].dst, ex->aux[i].sp, ex->aux[i].dp, ex->aux[i].w, ex->aux[i].h, &fp)) {
                    ex->aux[i].orig_kind = 14;
                    if (fp.action == 1U) {
                        ex->aux[i].kind = 6;
                    } else {
                        GCL6_LAUNCH_EX *nx = &ex->nodes[i];
                        memset(nx, 0, sizeof(*nx));
                        nx->magic = GCL6_MAGIC;
                        nx->grid[0] = fp.grid_x; nx->grid[1] = 1U; nx->grid[2] = 1U;
                        nx->block[0] = fp.block_x; nx->block[1] = 1U; nx->block[2] = 1U;
                        nx->prog_id = fp.prog_id;
                        nx->param_bytes = fp.param_bytes;
                        memcpy(nx->params, fp.params, fp.param_bytes);
                        ex->aux[i].kind = 0;
                    }
                }
            } else if ((ex->aux[i].kind == 4 || ex->aux[i].kind == 7 || ex->aux[i].kind == 8) &&
                       ex->aux[i].h <= 1U && ex->dev >= 0 && ex->dev < g_ndevs) {
                uint32_t zval = (ex->aux[i].kind == 4) ? (uint32_t)ex->aux[i].uc :
                                ((ex->aux[i].kind == 7) ? (ex->aux[i].val32 & 0xFFFFU) : ex->aux[i].val32);
                size_t width = (ex->aux[i].kind == 4) ? 1U : ((ex->aux[i].kind == 7) ? 2U : 4U);
                if (zval == 0U && ex->aux[i].len <= (SIZE_MAX / width)) {
                    uint64_t n = (uint64_t)ex->aux[i].len * (uint64_t)width;
                    uint64_t dVa = ex->aux[i].dst;
                    if (n >= 16ULL && n <= GCL_H2D_ZERO_BYTES && (((dVa | n) & 15ULL) == 0ULL)) {
                        gcl_h2d_ring_ensure(ex->dev);
                        if (g_devs[ex->dev].h2d_ring_va != 0ULL) {
                            uint64_t sVa = g_devs[ex->dev].h2d_ring_va + 2ULL * GCL_H2D_RING_BANK;
                            uint64_t doff = 0;
                            gcl_drv_buf *bd = find_buf_dev(dVa, ex->dev, &doff);
                            gcl_rs_fuse_plan fp;
                            if (bd && doff < bd->len && n <= bd->len - doff &&
                                gcl_cuda_rs_fuse_zero_memset(sVa, dVa, n, GCL_H2D_ZERO_BYTES, &fp) && fp.action == 2U) {
                                GCL6_LAUNCH_EX *nx = &ex->nodes[i];
                                memset(nx, 0, sizeof(*nx));
                                nx->magic = GCL6_MAGIC;
                                nx->grid[0] = fp.grid_x; nx->grid[1] = 1U; nx->grid[2] = 1U;
                                nx->block[0] = fp.block_x; nx->block[1] = 1U; nx->block[2] = 1U;
                                nx->prog_id = fp.prog_id;
                                nx->param_bytes = fp.param_bytes;
                                memcpy(nx->params, fp.params, fp.param_bytes);
                                ex->aux[i].orig_kind = ex->aux[i].kind;
                                ex->aux[i].kind = 0;
                            }
                        }
                    }
                }
            }
        }
        uint32_t off = 0;
        while (off < ex->count) {
            if (ex->aux[off].kind != 0) {
                if (gcl_graph_prof_on()) {
                    fprintf(stderr, "[GCL-AUX] cnt=%u idx=%u kind=%u dst=%llx src=%llx len=%zu\n",
                            ex->count, off, ex->aux[off].kind,
                            (unsigned long long)ex->aux[off].dst,
                            (unsigned long long)ex->aux[off].src, ex->aux[off].len);
                    fflush(stderr);
                }
                off++; continue;
            }
            uint32_t run = 0;
            while (off + run < ex->count && run < 2048U && ex->aux[off + run].kind == 0) run++;
            if (run >= 2U) {
                /* Pack universal hardware-semaphore multi-stream DAG schedule into rep[3] */
                if (gi_out.allow_dag_schedule) {
                    static int g_dag_dep_join = -1;
                    if (g_dag_dep_join < 0) g_dag_dep_join = getenv("GCL6_DAG_DEP_JOIN") ? 1 : 0;
                    uint64_t dag_stack[256];
                    uint64_t *dag_out = (run <= 256U) ? dag_stack : (uint64_t *)malloc((size_t)run * sizeof(uint64_t));
                    gcl_rs_dag_stats dst;
                    memset(&dst, 0, sizeof(dst));
                    if (dag_out && gcl_cuda_rs_dag_schedule_run(&ex->node_stream[off], &ex->node_max_xdep[off], dag_out, (size_t)run, off, g_dag_dep_join, &dst) && dst.scheduled) {
                        for (uint32_t k = 0; k < run; k++) ex->nodes[off + k].rep[3] = dag_out[k];
                        if (gcl_graph_prof_on()) {
                            fprintf(stderr, "[GCL-DAG] run=%u streams=%u waves=%u heads=%u joins=%u fused11=%u fusedN1=%u nb1=%u nb2=%u nb3p=%u\n",
                                    run, dst.streams, dst.waves, dst.heads, dst.joins, dst.fused_1_to_1, dst.fused_n_to_1, dst.nb1, dst.nb2, dst.nb3p);
                        }
                    }
                    if (dag_out && dag_out != dag_stack) free(dag_out);
                }
                if (off > 0U && ex->aux[off - 1U].kind == 9) ex->nodes[off].rep[2] |= 1ULL;
                uint64_t pq[8] = { GCL6_MAGIC, GCL6_OP_GRAPH_BUILD, (uint64_t)run, 0, 0, 0,0,0 };
                uint64_t pr[8] = { 0 };
                GCL6_REQ_PKT pkt = { 0 };
                DWORD pret = 0;
                pkt.hdr_ptr = (uint64_t)(uintptr_t)pq;
                pkt.hdr_bytes = sizeof(pq);
                pkt.rep_ptr = (uint64_t)(uintptr_t)pr;
                pkt.rep_bytes = sizeof(pr);
                pkt.put_ptr = (uint64_t)(uintptr_t)&ex->nodes[off];
                pkt.put_bytes = (uint32_t)((size_t)run * sizeof(GCL6_LAUNCH_EX));
                if (gcl_ioctl(dc->h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &pret, NULL) && pr[2] != 0) {
                    ex->seg_handle[off] = (uint32_t)pr[2];
                    if (pr[7] > 0ULL) {
                        ex->seg_start_qmd_va[off] = 0ULL;
                        ex->seg_dag_push_va[off] = pr[6];
                        ex->seg_dag_push_words[off] = (uint32_t)pr[7];
                    } else {
                        ex->seg_start_qmd_va[off] = pr[6];
                        ex->seg_dag_push_va[off] = 0ULL;
                        ex->seg_dag_push_words[off] = 0U;
                    }
                    ex->seg_last_tag[off] = 0U;
                    ex->seg_last_epoch[off] = 0ULL;
                    if (!(pr[2] & 511ULL) && getenv("GCL6_GRAPH_STATS"))
                        fprintf(stderr, "[GCL-SEGMENT] dev=%d handle=%llu nodes=%u used=%llu off=%llu bytes=%llu\n",
                                ex->dev, (unsigned long long)pr[2], run,
                                (unsigned long long)pr[3], (unsigned long long)pr[4], (unsigned long long)pr[5]);
                    ex->seg_len[off] = run;
                    for (uint32_t k = 0; k < run; k++) ex->node_seg_start[off + k] = off;
                } else {
                    DWORD gle = GetLastError();
                    fprintf(stderr, "[GCL-GBUILD-REJECT] dev=%d off=%u run=%u gle=%lu st=0x%llx maxLmem=%llu freeVram=%llu arenaUsed=%llu failStage=%llu\n",
                            ex->dev, off, run, (unsigned long)gle,
                            (unsigned long long)pr[3], (unsigned long long)pr[4],
                            (unsigned long long)pr[5], (unsigned long long)pr[6],
                            (unsigned long long)pr[7]);
                    if (getenv("GCL6_GRAPH_DIAG")) dump_hang_diag(dc->h, "GBUILD");
                    if (gcl_graph_prof_on()) {
                        fprintf(stderr, "[GCL-GBUILD-FAIL] off=%u run=%u pr2=%llu gle=%lu\n",
                                off, run, (unsigned long long)pr[2], (unsigned long)gle);
                        fflush(stderr);
                    }
                }
            }
            off += run;
        }
        for (uint32_t k = 0; k < ex->count; ++k)
            if (ex->node_seg_start[k] == 0xFFFFFFFFU)
                gcl_graph_restore_node(ex, k, src);
        if (ex->seg_handle[0] && ex->aux[ex->count-1].orig_kind==2 && gcl_graph_prof_on())
            fprintf(stderr,"[graph-read] dev=%d count=%u bytes=%zu\n",ex->dev,ex->count,ex->aux[ex->count-1].len);
    }
    *phGraphExec = ex;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphInstantiate_v2(CUgraphExec *phGraphExec, CUgraph hGraph, CUgraphNode *phErrorNode, char *logBuffer, size_t bufferSize) {
    (void)phErrorNode; (void)logBuffer; (void)bufferSize;
    return cuGraphInstantiate(phGraphExec, hGraph, 0);
}
DLLEXPORT CUresult cuGraphInstantiateWithFlags(CUgraphExec *phGraphExec, CUgraph hGraph, unsigned long long flags) {
    return cuGraphInstantiate(phGraphExec, hGraph, flags);
}
DLLEXPORT CUresult cuGraphExecDestroy(CUgraphExec hGraphExec) {
    if (!hGraphExec) return CUDA_SUCCESS;
    gcl_graph *g = (gcl_graph *)hGraphExec;
    if (g->dev >= 0 && g->dev < g_ndevs) {
        for (uint32_t i = 0; i < g->count; i++) {
            if (g->seg_handle[i]) {
                if (drv_req(g_devs[g->dev].h, GCL6_OP_GRAPH_DESTROY, (uint64_t)g->seg_handle[i], 0, NULL, 0, NULL, NULL))
                    return CUDA_ERROR_UNKNOWN;
                g->seg_handle[i] = 0U;
            }
        }
    }
    if (g->meta && InterlockedDecrement(&g->meta->refcnt) == 0) free(g->meta);
    gcl_graph_free_aux_owned(g);
    free(g);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemsetD16_v2(CUdeviceptr dstDevice, unsigned short us, size_t N);
DLLEXPORT CUresult cuMemsetD32_v2(CUdeviceptr dstDevice, unsigned int ui, size_t N);
static CUresult cuMemsetD16_impl(CUdeviceptr dstDevice, unsigned short us, size_t N, CUstream st, int is_async);
static CUresult cuMemsetD32_impl(CUdeviceptr dstDevice, unsigned int ui, size_t N, CUstream st, int is_async);
DLLEXPORT CUresult cuStreamWaitEvent(CUstream hStream, CUevent hEvent, unsigned int Flags);
DLLEXPORT CUresult cuMemcpy2D_v2(const void *pCopy);
static void watch_va_kern(const char *ctx, const char *name, const GCL6_LAUNCH_EX *x) {
    watch_va_init();
    if (!g_watch_va) return;
    for (uint32_t o = 0; o + 8 <= x->param_bytes && o < 256; o += 8) {
        uint64_t q = 0; memcpy(&q, x->params + o, 8);
        if (q >= g_watch_va - 0x100 && q <= g_watch_va + 0x100) {
            fprintf(stderr, "[WVA %s] %s +%u=%llx\n", ctx, name, o, (unsigned long long)q);
            fflush(stderr);
        }
    }
}
static CUresult gcl_replay_mem_batch(const gcl_graph_aux *a, int dev);
static CUresult cuGraphLaunch_impl(CUgraphExec hGraphExec, CUstream hStream);
DLLEXPORT CUresult cuGraphLaunch(CUgraphExec hGraphExec, CUstream hStream) {
    gcl_prof_inc(GCL_PROF_GRAPH_LAUNCHES);
    if (!qpc_prof_on()) return cuGraphLaunch_impl(hGraphExec, hStream);
    int d = g_qp_gl_depth++;
    LONG64 t0 = (d == 0) ? qp_now() : 0;
    CUresult r = cuGraphLaunch_impl(hGraphExec, hStream);
    g_qp_gl_depth = d;
    if (d == 0) {
        InterlockedIncrement64(&g_qp_gl_cnt);
        InterlockedAdd64(&g_qp_gl_ticks, qp_now() - t0);
        if (hGraphExec) InterlockedAdd64(&g_qp_gl_nodes, (LONG64)((gcl_graph *)hGraphExec)->count);
    }
    return r;
}
static CUresult cuGraphLaunch_impl(CUgraphExec hGraphExec, CUstream hStream) {
    (void)hStream;
    if (!hGraphExec) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraphExec;
    if (!g->count) return CUDA_SUCCESS;
    gcl_drv_dev *dc = &g_devs[g->dev];
    if (g->cond_h_cnt && dc->cond_slab_host && dc->cond_def && dc->cond_assign) {
        for (uint32_t c = 0; c < g->cond_h_cnt && c < 64U; c++) {
            uint32_t slot = g->cond_h_slot[c];
            if (slot < GCL_COND_SLAB_MAX && dc->cond_assign[slot]) {
                *(volatile uint32_t *)(dc->cond_slab_host + (size_t)slot * 16U) = dc->cond_def[slot];
            }
        }
    }
    ensure_um_doorbell(g->dev);
    if (dc->d2d_q_cnt || dc->w32_cnt || dc->nbatch) {
        CUresult rc = flush_dev_batch(g->dev);
        if (rc != CUDA_SUCCESS) return rc;
    }
    {
        uint64_t cur_st = (uint64_t)(uintptr_t)hStream;
        int cur_nb = gcl_stream_is_nb_raw(hStream);
        if (!dc->hw_pending && dc->nbatch == 0U) dc->gr_all_nonblocking = cur_nb;
        else dc->gr_all_nonblocking = (dc->gr_all_nonblocking && cur_nb);
        if (dc->last_gr_stream != 0ULL && cur_st != dc->last_gr_stream) dc->gr_multi_stream = 1;
        dc->last_gr_stream = cur_st;
    }
    DWORD ret = 0;
    static uint32_t g_gcap_cached = 0U;
    if (!g_gcap_cached) {
        uint32_t gc = GCL_MAX_BATCH;
        const char *ev = getenv("GCL6_GRAPH_CAP");
        if (ev && atoi(ev) > 0 && atoi(ev) <= GCL_MAX_BATCH) gc = (uint32_t)atoi(ev);
        g_gcap_cached = gc;
    }
    uint32_t gcap = g_gcap_cached;
    int gprof = gcl_graph_prof_on();
    ULONGLONG gp_t0 = gprof ? GetTickCount64() : 0;
    uint32_t gp_seg = 0, gp_aux = 0, gp_k1 = 0, gp_kb = 0;
    uint32_t off = 0;
    while (off < g->count) {
        if (g->disabled[off]) { ++off; continue; }
        if (g->aux[off].kind != 0) {
            gp_aux++;
            gcl_graph_aux *a = &g->aux[off++];
            LONG64 qp_at0 = qpc_prof_on() ? qp_now() : 0;
            if (qp_at0) {
                InterlockedIncrement64(&g_qp_gl_aux_cnt);
                if (a->kind < 20) InterlockedIncrement64(&g_qp_gl_aux_kind[a->kind]);
            }
            CUresult ar = CUDA_SUCCESS;
            if (a->kind == 1)      ar = cuMemcpyDtoD_v2((CUdeviceptr)a->dst, (CUdeviceptr)a->src, a->len);
            else if (a->kind == 17) ar = gcl_peer3d((const void *)(uintptr_t)a->src, NULL, 0);
            else if (a->kind == 19) {
                uint32_t nidx = off - 1U;
                CUfunction efnh = g->node_fn[nidx];
                gcl_rs_func_info efn;
                memset(&efn, 0, sizeof(efn));
                int has_efn = (efnh && gcl_cuda_rs_mod_func_get_info((uint64_t)(uintptr_t)efnh, &efn) == CUDA_SUCCESS);
                GCL6_LAUNCH_EX *enx = &g->nodes[nidx];
                gcl_drv_dev *edc = &g_devs[g->dev];
                if (edc->d2d_q_cnt) flush_dev_d2d_q(g->dev);
                if (edc->w32_cnt) flush_dev_w32_why(g->dev, 6);
                if (edc->nbatch) flush_dev_batch(g->dev);
                uint8_t *ecb = NULL;
                uint64_t eva = 0ULL;
                int eslot = (has_efn && a->src && a->len && a->len <= 65536U) ? gcl_ext_cb_alloc_slot(g->dev, &ecb, &eva) : -1;
                if (eslot >= 0 && ecb && eva) {
                    uint32_t epid_d = 0U; uint64_t ecva_d = 0ULL, ecb2_d = 0ULL;
                    gcl_rs_mod_dev_const edc_mod;
                    memset(&edc_mod, 0, sizeof(edc_mod));
                    (void)gcl_cuda_rs_mod_func_get_loaded_dev((uint64_t)(uintptr_t)efnh, g->dev, &epid_d, &ecva_d, &ecb2_d);
                    if (efn.mod_handle) (void)gcl_cuda_rs_mod_get_dev_const(efn.mod_handle, g->dev, &edc_mod);
                    memcpy(ecb, (const void *)(uintptr_t)a->src, (size_t)a->len);
                    uint32_t va_lo = (uint32_t)eva, va_hi = (uint32_t)(eva >> 32);
                    memcpy(ecb + 16U * 4U, &va_lo, 4U);
                    memcpy(ecb + 17U * 4U, &va_hi, 4U);
                    edc->batch[0] = *enx;
                    edc->batch_code_va[0] = ecva_d;
                    edc->batch_code_bytes[0] = (uint32_t)efn.text_sz;
                    edc->batch_cb2_va[0] = ecb2_d;
                    edc->batch_cb2_sz[0] = (uint32_t)efn.c2_sz;
                    edc->batch_cb3_va[0] = edc_mod.cb3_va;
                    edc->batch_cb3_sz[0] = edc_mod.cb3_va ? (uint32_t)edc_mod.cb3_sz : 0U;
                    edc->batch_cb4_va[0] = edc_mod.cb4_va;
                    edc->batch_cb4_sz[0] = edc_mod.cb4_va ? (uint32_t)edc_mod.cb4_sz : 0U;
                    edc->batch_stream[0] = hStream;
                    edc->batch_ext_cb_va[0] = eva;
                    edc->batch_ext_cb_sz[0] = (uint32_t)a->len;
                    edc->batch_ext_cb_slot[0] = eslot;
                    edc->nbatch = 1U;
                    if (flush_dev_batch(g->dev) != 0) ar = (CUresult)719;
                } else {
                    ar = CUDA_ERROR_OUT_OF_MEMORY;
                }
            }
            else if (a->kind == 16) ar = gcl_replay_mem_batch(a,g->dev);
            else if (a->kind == 15) {
                /* Fast GPU-only BAR1 peer copy inside CUDA Graph (both sdev==g->dev and ddev==g->dev) */
                int sdev = (int)a->sp, ddev = (int)a->dp;
                uint64_t os = 0, od = 0;
                gcl_drv_buf *bs = find_buf_dev(a->src, sdev, &os);
                gcl_drv_buf *bd = find_buf_dev(a->dst, ddev, &od);
                int gpu_peer_done = 0;
                if (bs && bd && (sdev == g->dev || ddev == g->dev) && sdev != ddev && a->len >= 16 &&
                    ((a->src | a->dst | a->len) & 15) == 0 && !(gcl_env_flags() & GCL_ENV_NO_PEER_BAR1)) {
                    if (sdev == g->dev) {
                        uint64_t peer_dst_va = gcl_resolve_peer_bar1_va(sdev, ddev, bd, od, a->dst, a->len, 1);
                        if (peer_dst_va) {
                            int hold_shared = (InterlockedCompareExchange(&g_devs[ddev].peer_imported_count, 0, 0) == 0);
                            if (hold_shared) {
                                AcquireSRWLockShared(&gcl_peer_transfer);
                                peer_dst_va = gcl_resolve_peer_bar1_va(sdev, ddev, bd, od, a->dst, a->len, 0);
                            }
                            if (peer_dst_va) {
                                ar = gcl_queue_d2d_batch_st(sdev, a->src, peer_dst_va, a->len, hStream);
                                if (ar == CUDA_SUCCESS && (g_devs[sdev].nbatch || g_devs[sdev].w32_cnt || g_devs[sdev].d2d_q_cnt))
                                    ar = flush_dev_batch(sdev);
                                if (ar == CUDA_SUCCESS) {
                                    g_devs[ddev].um_dirty = 1;
                                    if (g_devs[ddev].um_ready && g_devs[ddev].um.sem_va) {
                                        volatile uint32_t *dust = (volatile uint32_t *)(uintptr_t)(g_devs[ddev].um.sem_va + 0x100);
                                        InterlockedOr((volatile LONG *)&dust[4], 2);
                                    }
                                    gcl_peer_stat(0, sdev, ddev, a->len);
                                    gcl_prof_inc(GCL_PROF_P2P_UM_GR_COPIES);
                                    gpu_peer_done = 1;
                                }
                            }
                            if (hold_shared) ReleaseSRWLockShared(&gcl_peer_transfer);
                        }
                    } else {
                        /* ddev == g->dev: try Case B (CE2 posted write + peer_sem), else BAR1 pull */
                        uint64_t peer_dst_va = gcl_resolve_peer_bar1_va(sdev, ddev, bd, od, a->dst, a->len, 1);
                        if (peer_dst_va && !(gcl_env_flags() & GCL_ENV_NO_PEER_CE2_PUSH)) {
                            ensure_um_doorbell(sdev);
                            ensure_um_doorbell(ddev);
                            int um_gr_push_init = gcl_cuda_rs_xfer_plan_peer_case_b_um_gr(
                                a->src, peer_dst_va, (uint64_t)a->len,
                                gcl_cuda_rs_copy_sass_supported(g_devs[sdev].boot0),
                                g_devs[sdev].um_ready ? 1 : 0, g_devs[sdev].um.push_va != 0ULL ? 1 : 0,
                                (gcl_env_flags() & GCL_ENV_NO_UM_GPFIFO) ? 1 : 0);
                            if (g_devs[sdev].um_ready && g_devs[ddev].um_ready && (um_gr_push_init || g_devs[sdev].um.ce_ready)) {
                                (void)gcl_ensure_um_ext_ring(sdev);
                                (void)gcl_ensure_um_ext_ring(ddev);
                                (void)gcl_ensure_peer_sem(sdev);
                                (void)gcl_ensure_peer_sem(ddev);
                                if (g_devs[sdev].um_ext_cpu && g_devs[ddev].um_ext_cpu &&
                                    g_peer_sem_va[sdev] && g_peer_sem_va[ddev]) {
                                    int ok = 1;
                                    uint32_t seq1 = 0U, seq2 = 0U;
                                    if (g_devs[ddev].nbatch || g_devs[ddev].w32_cnt || g_devs[ddev].d2d_q_cnt || g_devs[ddev].hw_pending) {
                                        CRITICAL_SECTION *dcs = g_devs[ddev].dev_cs_init ? &g_devs[ddev].dev_cs : (g_cs_init ? &g_um_cs : NULL);
                                        if (dcs) EnterCriticalSection(dcs);
                                        if ((g_devs[ddev].nbatch || g_devs[ddev].w32_cnt || g_devs[ddev].d2d_q_cnt) &&
                                            flush_dev_batch(ddev) != CUDA_SUCCESS) ok = 0;
                                        if (ok && g_devs[ddev].hw_pending) {
                                            seq1 = ++g_devs[ddev].peer_ev_seq;
                                            if (seq1 == 0U) {
                                                (void)sync_dev_hw(ddev);
                                                if (g_peer_sem_cpu) g_peer_sem_cpu[ddev * 16] = 0U;
                                                seq1 = ++g_devs[ddev].peer_ev_seq;
                                            }
                                            if (g_devs[ddev].hw_pending) {
                                                uint64_t pva_d = g_peer_sem_va[ddev] + (uint64_t)ddev * 64ULL;
                                                if (!gcl_um_emit_peer_sem_locked(ddev, pva_d, seq1, 0x00100001U, 0)) ok = 0;
                                            } else {
                                                seq1 = 0U;
                                            }
                                        }
                                        if (dcs) LeaveCriticalSection(dcs);
                                    }
                                    if (ok) {
                                        CRITICAL_SECTION *scs = g_devs[sdev].dev_cs_init ? &g_devs[sdev].dev_cs : (g_cs_init ? &g_um_cs : NULL);
                                        int hold_shared = (InterlockedCompareExchange(&g_devs[ddev].peer_imported_count, 0, 0) == 0);
                                        if (hold_shared) {
                                            AcquireSRWLockShared(&gcl_peer_transfer);
                                            peer_dst_va = gcl_resolve_peer_bar1_va(sdev, ddev, bd, od, a->dst, a->len, 0);
                                            if (!peer_dst_va) ok = 0;
                                        }
                                        if (ok) {
                                            if (scs) EnterCriticalSection(scs);
                                            if ((g_devs[sdev].nbatch || g_devs[sdev].w32_cnt || g_devs[sdev].d2d_q_cnt) &&
                                                flush_dev_batch(sdev) != CUDA_SUCCESS) ok = 0;
                                            if (ok && seq1 != 0U) {
                                                uint64_t pva_s_wait = g_peer_sem_va[sdev] + (uint64_t)ddev * 64ULL;
                                                if (!gcl_um_emit_peer_sem_locked(sdev, pva_s_wait, seq1, 0x00001003U, 0)) ok = 0;
                                            }
                                            if (ok) {
                                                int use_gr = gcl_cuda_rs_xfer_plan_peer_case_b_um_gr(
                                                    a->src, peer_dst_va, (uint64_t)a->len,
                                                    gcl_cuda_rs_copy_sass_supported(g_devs[sdev].boot0),
                                                    g_devs[sdev].um_ready ? 1 : 0, g_devs[sdev].um.push_va != 0ULL ? 1 : 0,
                                                    (gcl_env_flags() & GCL_ENV_NO_UM_GPFIFO) ? 1 : 0);
                                                if (use_gr) {
                                                    if (gcl_queue_d2d_batch_st(sdev, a->src, peer_dst_va, a->len, NULL) != CUDA_SUCCESS ||
                                                        flush_dev_batch(sdev) != CUDA_SUCCESS) {
                                                        ok = 0;
                                                    } else {
                                                        gcl_prof_inc(GCL_PROF_P2P_UM_GR_COPIES);
                                                    }
                                                } else {
                                                    GCL6_VRAM_XFER xf = { GCL6_MAGIC, bs->id, 8U, os, (uint64_t)a->len, peer_dst_va, 0ULL };
                                                    DWORD ret = 0;
                                                    if (!gcl_ioctl(g_devs[sdev].h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL) || xf.rep != (uint64_t)a->len) {
                                                        ok = 0;
                                                    } else {
                                                        g_devs[sdev].hw_pending = 1;
                                                        g_devs[sdev].um_dirty = 1;
                                                        gcl_prof_inc(GCL_PROF_P2P_KMD_COPIES);
                                                    }
                                                }
                                            }
                                            if (ok) {
                                                seq2 = ++g_devs[sdev].peer_ev_seq;
                                                if (seq2 == 0U) {
                                                    (void)sync_dev_hw(sdev);
                                                    if (g_peer_sem_cpu) g_peer_sem_cpu[sdev * 16] = 0U;
                                                    seq2 = ++g_devs[sdev].peer_ev_seq;
                                                }
                                                {
                                                    uint64_t pva_s_rel = g_peer_sem_va[sdev] + (uint64_t)sdev * 64ULL;
                                                    if (!gcl_um_emit_peer_sem_locked(sdev, pva_s_rel, seq2, 0x00100001U, 0)) ok = 0;
                                                }
                                            }
                                            if (scs) LeaveCriticalSection(scs);
                                        }
                                        if (hold_shared) ReleaseSRWLockShared(&gcl_peer_transfer);
                                    }
                                    if (ok && seq2 != 0U) {
                                        CRITICAL_SECTION *dcs = g_devs[ddev].dev_cs_init ? &g_devs[ddev].dev_cs : (g_cs_init ? &g_um_cs : NULL);
                                        if (dcs) EnterCriticalSection(dcs);
                                        {
                                            uint64_t pva_d_wait = g_peer_sem_va[ddev] + (uint64_t)sdev * 64ULL;
                                            if (!gcl_um_emit_peer_sem_locked(ddev, pva_d_wait, seq2, 0x00001003U, 1)) ok = 0;
                                        }
                                        if (dcs) LeaveCriticalSection(dcs);
                                    }
                                    if (ok) {
                                        ar = CUDA_SUCCESS;
                                        gcl_peer_stat(0, sdev, ddev, a->len);
                                        gpu_peer_done = 1;
                                    }
                                }
                            }
                        }
                        if (!gpu_peer_done) {
                            uint64_t peer_src_va = gcl_resolve_peer_bar1_va(ddev, sdev, bs, os, a->src, a->len, 1);
                            if (peer_src_va) {
                                int hold_shared = (InterlockedCompareExchange(&g_devs[sdev].peer_imported_count, 0, 0) == 0);
                                if (hold_shared) {
                                    AcquireSRWLockShared(&gcl_peer_transfer);
                                    peer_src_va = gcl_resolve_peer_bar1_va(ddev, sdev, bs, os, a->src, a->len, 0);
                                }
                                if (peer_src_va) {
                                    ar = gcl_queue_d2d_batch_st(ddev, peer_src_va, a->dst, a->len, hStream);
                                    if (ar == CUDA_SUCCESS && (g_devs[ddev].nbatch || g_devs[ddev].w32_cnt || g_devs[ddev].d2d_q_cnt))
                                        ar = flush_dev_batch(ddev);
                                    if (ar == CUDA_SUCCESS) {
                                        g_devs[ddev].um_dirty = 1;
                                        if (g_devs[ddev].um_ready && g_devs[ddev].um.sem_va) {
                                            volatile uint32_t *dust = (volatile uint32_t *)(uintptr_t)(g_devs[ddev].um.sem_va + 0x100);
                                            InterlockedOr((volatile LONG *)&dust[4], 2);
                                        }
                                        gcl_peer_stat(0, sdev, ddev, a->len);
                                        gpu_peer_done = 1;
                                    }
                                }
                                if (hold_shared) ReleaseSRWLockShared(&gcl_peer_transfer);
                            }
                        }
                    }
                    if (!gpu_peer_done && bd) {
                        static int miss_logged = 0;
                        if (miss_logged < 8) {
                            miss_logged++;
                            NLOG("[peer-miss] %d->%d len=%zu bd_len=%zu od=%llu bd_pa=0x%llx bar1=[0x%llx..+0x%llx]\n",
                                    sdev, ddev, a->len, bd->len, (unsigned long long)od,
                                    (unsigned long long)bd->vram_pa, (unsigned long long)g_devs[ddev].bar1_mapped_base, (unsigned long long)g_devs[ddev].bar1_mapped_bytes);
                        }
                    }
                }
                if (!gpu_peer_done) {
                    g_graph_peer_copy = 1;
                    ar = gcl_memcpy_peer_devs(a->dst, ddev, a->src, sdev, a->len);
                    g_graph_peer_copy = 0;
                } else if (ar == CUDA_SUCCESS && dc->hw_pending && dc->pending_tag) {
                    gcl_stream_mark_gr(hStream, dc->um_epoch, dc->pending_tag);
                    dc->nb_graph_tag = gcl_stream_is_nb_raw(hStream) ? dc->pending_tag : 0U;
                    dc->nb_graph_stream = (uint64_t)(uintptr_t)hStream;
                    dc->nb_graph_epoch = dc->um_epoch;
                    dc->ce_upload_stream = 0;
                }
            }
            else if (a->kind == 2) ar = cuMemcpyDtoH_v2((void *)(uintptr_t)a->dst, (CUdeviceptr)a->src, a->len);
            else if (a->kind == 3) {
                int async_h2d_ok = (dc->um_ready && dc->um.push_va != 0ULL && (a->len & 3ULL) == 0ULL) &&
                    ((a->len >= 4U && a->len <= 256U && (a->dst & 3ULL) == 0ULL && gcl_w32_on()) ||
                     (a->len >= 16U && a->len <= (256U * 1024U) && (a->dst & 15ULL) == 0ULL));
                if (a->len == 0U) {
                    ar = CUDA_SUCCESS;
                } else if (async_h2d_ok) {
                    ar = cuMemcpyHtoDAsync_v2_impl((CUdeviceptr)a->dst, (const void *)(uintptr_t)a->src, a->len, hStream);
                } else {
                    if (dc->hw_pending) g_sync_why = "graph_h2d";
                    ar = (dc->hw_pending ? sync_dev_hw(g->dev) : CUDA_SUCCESS);
                    if (ar == CUDA_SUCCESS) ar = cuMemcpyHtoD_v2((CUdeviceptr)a->dst, (const void *)(uintptr_t)a->src, a->len);
                }
            }
            else if (a->kind == 4) {
                if (a->h > 1U && a->sp > a->w) {
                    for (uint32_t y = 0; y < a->h; y++) {
                        ar = cuMemsetD8_impl((CUdeviceptr)(a->dst + (uint64_t)y * a->sp), a->uc, a->w, hStream, 1);
                        if (ar != CUDA_SUCCESS) break;
                    }
                } else {
                    ar = cuMemsetD8_impl((CUdeviceptr)a->dst, a->uc, a->len, hStream, 1);
                }
            }
            else if (a->kind == 5) {
                ar = sync_dev_hw(g->dev);
                if (ar != CUDA_SUCCESS) return ar;
                if (a->dst) {
                    if (a->uc == 1) ((void (*)(CUstream, CUresult, void *))(uintptr_t)a->dst)(hStream, CUDA_SUCCESS, (void *)(uintptr_t)a->src);
                    else ((void (*)(void *))(uintptr_t)a->dst)((void *)(uintptr_t)a->src);
                }
            }
            else if (a->kind == 6) { /* EMPTY */ }
            else if (a->kind == 7) {
                if (a->h > 1U && a->sp > a->w * 2U) {
                    for (uint32_t y = 0; y < a->h; y++) {
                        ar = cuMemsetD16_impl((CUdeviceptr)(a->dst + (uint64_t)y * a->sp), (unsigned short)a->val32, a->w, hStream, 1);
                        if (ar != CUDA_SUCCESS) break;
                    }
                } else {
                    ar = cuMemsetD16_impl((CUdeviceptr)a->dst, (unsigned short)a->val32, a->len, hStream, 1);
                }
            }
            else if (a->kind == 8) {
                if (a->h > 1U && a->sp > a->w * 4U) {
                    for (uint32_t y = 0; y < a->h; y++) {
                        ar = cuMemsetD32_impl((CUdeviceptr)(a->dst + (uint64_t)y * a->sp), a->val32, a->w, hStream, 1);
                        if (ar != CUDA_SUCCESS) break;
                    }
                } else {
                    ar = cuMemsetD32_impl((CUdeviceptr)a->dst, a->val32, a->len, hStream, 1);
                }
            }
            else if (a->kind == 9) ar = cuEventRecord((CUevent)(uintptr_t)a->dst, hStream);
            else if (a->kind == 10) ar = cuStreamWaitEvent(hStream, (CUevent)(uintptr_t)a->dst, 0);
            else if (a->kind == 11 && a->dst) {
                CUgraphExec childExec = (CUgraphExec)(uintptr_t)a->src;
                if (!childExec) {
                    ar = cuGraphInstantiate(&childExec, (CUgraph)(uintptr_t)a->dst, 0);
                    if (ar == CUDA_SUCCESS && childExec) {
                        a->src = (uint64_t)(uintptr_t)childExec;
                        a->flags |= GCL_AUX_FLAG_OWNED_SRC;
                    }
                } else {
                    ar = CUDA_SUCCESS;
                }
                if (ar == CUDA_SUCCESS && childExec) {
                    ar = cuGraphLaunch(childExec, hStream);
                }
            }
            else if (a->kind == 12 || a->kind == 13) { /* MEM_ALLOC / MEM_FREE tracked on graph */ }
            else if (a->kind == 14) {
                struct {
                    size_t srcXInBytes, srcY; int srcMemoryType; const void *srcHost; CUdeviceptr srcDevice; void *srcArray; size_t srcPitch;
                    size_t dstXInBytes, dstY; int dstMemoryType; void *dstHost; CUdeviceptr dstDevice; void *dstArray; size_t dstPitch;
                    size_t WidthInBytes, Height;
                } m2d;
                memset(&m2d, 0, sizeof(m2d));
                m2d.srcMemoryType = (int)(a->uc & 0xFU);
                m2d.dstMemoryType = (int)((a->uc >> 4) & 0xFU);
                if (m2d.srcMemoryType == 1) m2d.srcHost = (const void *)(uintptr_t)a->src;
                else m2d.srcDevice = (CUdeviceptr)a->src;
                if (m2d.dstMemoryType == 1) m2d.dstHost = (void *)(uintptr_t)a->dst;
                else m2d.dstDevice = (CUdeviceptr)a->dst;
                m2d.srcPitch = a->sp;
                m2d.dstPitch = a->dp;
                m2d.WidthInBytes = a->w;
                m2d.Height = a->h;
                ar = cuMemcpy2D_v2(&m2d);
            }
            else if (a->kind == 18 && a->src) {
                gcl_cond_node *cn = (gcl_cond_node *)(uintptr_t)a->src;
                ar = sync_dev_hw(g->dev);
                if (ar != CUDA_SUCCESS) return ar;
                uint32_t off_b = 0U;
                volatile uint32_t *hptr = NULL;
                if (dc->cond_slab_host && gcl_cuda_rs_cond_handle_offset(cn->handle, dc->cond_slab_va, &off_b)) {
                    hptr = (volatile uint32_t *)(dc->cond_slab_host + off_b);
                }
                uint32_t val = hptr ? *hptr : 0U;
                if (cn->ctype == 1U) {
                    uint32_t iters = 0U, max_iters = gcl_cuda_rs_cond_max_while_iters();
                    while (gcl_cuda_rs_cond_select_body(cn->ctype, cn->size, val) == 0U && cn->bodies[0]) {
                        if (!cn->body_exec[0]) ar = cuGraphInstantiate(&cn->body_exec[0], cn->bodies[0], 0);
                        if (ar != CUDA_SUCCESS || !cn->body_exec[0]) break;
                        ar = cuGraphLaunch(cn->body_exec[0], hStream);
                        if (ar != CUDA_SUCCESS) break;
                        ar = sync_dev_hw(g->dev);
                        if (ar != CUDA_SUCCESS) break;
                        val = hptr ? *hptr : 0U;
                        if (++iters > max_iters) { ar = CUDA_ERROR_UNKNOWN; break; }
                    }
                } else {
                    uint32_t bi = gcl_cuda_rs_cond_select_body(cn->ctype, cn->size, val);
                    if (bi < cn->size && cn->bodies[bi]) {
                        if (!cn->body_exec[bi]) ar = cuGraphInstantiate(&cn->body_exec[bi], cn->bodies[bi], 0);
                        if (ar == CUDA_SUCCESS && cn->body_exec[bi]) ar = cuGraphLaunch(cn->body_exec[bi], hStream);
                    }
                }
            }
            if (qp_at0) InterlockedAdd64(&g_qp_gl_aux_ticks, qp_now() - qp_at0);
            if (ar != CUDA_SUCCESS) return ar;
            if (dc->d2d_q_cnt) { ar = flush_dev_d2d_q(g->dev); if (ar != CUDA_SUCCESS) return ar; }
            if (dc->w32_cnt) { ar = flush_dev_w32_why(g->dev, 7); if (ar != CUDA_SUCCESS) return ar; }
            if (dc->nbatch) { ar = flush_dev_batch(g->dev); if (ar != CUDA_SUCCESS) return ar; }
            continue;
        }
        if (g->seg_handle[off] != 0 && g->seg_len[off] >= 2U) {
            int use_dev_cs = dc->dev_cs_init;
            if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
            if (g->seg_dirty[off]) {
                            LONG64 qp_ut0 = qpc_prof_on() ? qp_now() : 0;
                uint64_t uq[8] = { GCL6_MAGIC, GCL6_OP_GRAPH_UPDATE, (uint64_t)g->seg_handle[off], (uint64_t)g->seg_len[off], 0, 0,0,0 };
                uint64_t ur[8] = { 0 };
                GCL6_REQ_PKT upkt = { 0 };
                DWORD uret = 0;
                upkt.hdr_ptr = (uint64_t)(uintptr_t)uq; upkt.hdr_bytes = sizeof(uq);
                upkt.rep_ptr = (uint64_t)(uintptr_t)ur; upkt.rep_bytes = sizeof(ur);
                upkt.put_ptr = (uint64_t)(uintptr_t)&g->nodes[off];
                upkt.put_bytes = (uint32_t)((size_t)g->seg_len[off] * sizeof(GCL6_LAUNCH_EX));
                if (!gcl_ioctl(dc->h, IOCTL_GCL6_REQ, &upkt, sizeof(upkt), &upkt, sizeof(upkt), &uret, NULL) || !ur[2]) {
                    DWORD gle = GetLastError();
                    uint32_t old_h = g->seg_handle[off];
                    uint32_t run = g->seg_len[off];
                    if (drv_req(dc->h, GCL6_OP_GRAPH_DESTROY, (uint64_t)old_h, 0, NULL, 0, NULL, NULL)) {
                        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                        return CUDA_ERROR_UNKNOWN;
                    }
                    g->seg_handle[off] = 0U;
                    uint64_t bq[8] = { GCL6_MAGIC, GCL6_OP_GRAPH_BUILD, (uint64_t)run, 0, 0, 0,0,0 };
                    uint64_t br[8] = { 0 };
                    GCL6_REQ_PKT bpkt = { 0 };
                    DWORD bret = 0;
                    bpkt.hdr_ptr = (uint64_t)(uintptr_t)bq; bpkt.hdr_bytes = sizeof(bq);
                    bpkt.rep_ptr = (uint64_t)(uintptr_t)br; bpkt.rep_bytes = sizeof(br);
                    bpkt.put_ptr = (uint64_t)(uintptr_t)&g->nodes[off];
                    bpkt.put_bytes = (uint32_t)((size_t)run * sizeof(GCL6_LAUNCH_EX));
                    if (gcl_ioctl(dc->h, IOCTL_GCL6_REQ, &bpkt, sizeof(bpkt), &bpkt, sizeof(bpkt), &bret, NULL) && br[2] != 0) {
                        g->seg_handle[off] = (uint32_t)br[2];
                        if (br[7] > 0ULL) {
                            g->seg_start_qmd_va[off] = 0ULL;
                            g->seg_dag_push_va[off] = br[6];
                            g->seg_dag_push_words[off] = (uint32_t)br[7];
                        } else {
                            g->seg_start_qmd_va[off] = br[6];
                            g->seg_dag_push_va[off] = 0ULL;
                            g->seg_dag_push_words[off] = 0U;
                        }
                        g->seg_last_tag[off] = 0U;
                        g->seg_last_epoch[off] = 0ULL;
                        g->seg_dirty[off] = 0;
                        if (gcl_graph_prof_on()) {
                            fprintf(stderr, "[nvcuda] graphUpdate fallback rebuild ok old_h=%u new_h=%u off=%u len=%u (gle=%lu)\n",
                                    old_h, g->seg_handle[off], off, run, (unsigned long)gle);
                        }
                    } else {
                        DWORD bgle = GetLastError();
                        fprintf(stderr, "[nvcuda] graphUpdate fail h=%u off=%u len=%u ur2=%llu gle=%lu rebuild_br2=%llu bgle=%lu\n",
                                old_h, off, run, (unsigned long long)ur[2], (unsigned long)gle,
                                (unsigned long long)br[2], (unsigned long)bgle);
                        fflush(stderr);
                        for (uint32_t k = 0; k < run && off + k < g->count; ++k)
                            gcl_graph_restore_node(g, off + k, NULL);
                        g->seg_len[off] = 0U;
                        g->seg_start_qmd_va[off] = 0ULL;
                        g->seg_dag_push_va[off] = 0ULL;
                        g->seg_dag_push_words[off] = 0U;
                        g->seg_dirty[off] = 0U;
                        for (uint32_t k = 0; k < run && off + k < g->count; k++) g->node_seg_start[off + k] = 0xFFFFFFFFU;
                        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                        return CUDA_ERROR_UNKNOWN;
                    }
                } else {
                    g->seg_start_qmd_va[off] = ur[6];
                    g->seg_dag_push_va[off] = 0ULL;
                    g->seg_dag_push_words[off] = 0U;
                    g->seg_dirty[off] = 0;
                }
                if (qp_ut0) {
                    InterlockedIncrement64(&g_qp_gl_upd_cnt);
                    InterlockedAdd64(&g_qp_gl_upd_ticks, qp_now() - qp_ut0);
                }
            }
            uint32_t prev_seg_handle = dc->last_seg_handle;
            {
                dc->last_seg_handle = g->seg_handle[off];
                dc->last_seg_count = g->seg_len[off];
                dc->last_seg_fn0 = g->node_fn[off];
                dc->last_seg_pid0 = g->nodes[off].prog_id;
                if (off + 1U < g->count) {
                    dc->last_seg_fn1 = g->node_fn[off + 1U];
                    dc->last_seg_pid1 = g->nodes[off + 1U].prog_id;
                } else {
                    dc->last_seg_fn1 = NULL;
                    dc->last_seg_pid1 = 0U;
                }
                static int g_log_kern = -1;
                if (g_log_kern < 0) { const char *ev = getenv("GCL6_LOG_KERN"); g_log_kern = (ev && ev[0] && ev[0] != '0') ? 1 : 0; }
                if (g_log_kern) {
                    const char *n0 = gcl_seg_node_name(dc->last_seg_fn0, dc->last_seg_pid0);
                    const char *n1 = gcl_seg_node_name(dc->last_seg_fn1, dc->last_seg_pid1);
                    fprintf(stderr, "[kern] gexec h=%u prev_h=%u off=%u/%u cnt=%u n0='%s' n1='%s'\n",
                            dc->last_seg_handle, prev_seg_handle, off, g->count, dc->last_seg_count, n0, n1);
                    fflush(stderr);
                }
                watch_va_init();
                if (g_watch_va) {
                    for (uint32_t di = off; di < off + g->seg_len[off] && di < g->count; di++) {
                        if (g->node_fn[di]) watch_va_kern("G", gcl_fn_name(g->node_fn[di]), &g->nodes[di]);
                        else {
                            const GCL6_LAUNCH_EX *nx = &g->nodes[di];
                            if (nx->prog_id == 0xFFFFU || nx->prog_id == 0xFFFEU) {
                                uint64_t fs = 0, fd = 0, flen = 0;
                                if (nx->param_bytes >= 16U) { memcpy(&fs, nx->params + 0, 8); memcpy(&fd, nx->params + 8, 8); }
                                if (nx->prog_id == 0xFFFFU && nx->param_bytes >= 20U) { uint32_t n16 = 0; memcpy(&n16, nx->params + 16, 4); flen = (uint64_t)n16 * 16ULL; }
                                else if (nx->prog_id == 0xFFFEU && nx->param_bytes >= 32U) { uint32_t dp = 0, hh = 0; memcpy(&dp, nx->params + 20, 4); memcpy(&hh, nx->params + 28, 4); flen = (uint64_t)dp * (uint64_t)hh; }
                                if (!flen) flen = 1ULL;
                                if ((fs <= g_watch_va + 0x100 && fs + flen > g_watch_va - 0x100) ||
                                    (fd <= g_watch_va + 0x100 && fd + flen > g_watch_va - 0x100)) {
                                    fprintf(stderr, "[WVA GFUSED] h=%u idx=%u pid=0x%x src=%llx dst=%llx len=%llu\n",
                                            g->seg_handle[off], di, nx->prog_id,
                                            (unsigned long long)fs, (unsigned long long)fd, (unsigned long long)flen);
                                        }
                            }
                        }
                    }
                    if (g->seg_handle[off] == 1U || g->seg_handle[off] == 2U) {
                        static int snap_cnt = 0;
                        if (snap_cnt < 16) {
                            uint32_t sv[4] = {0};
                            sync_dev_hw(g->dev);
                            cuMemcpyDtoH_v2(sv, (CUdeviceptr)g_watch_va, sizeof(sv));
                            fprintf(stderr, "[WVA SNAP #%d] before h=%u off=%u *(va)=%08x %08x %08x %08x\n",
                                    snap_cnt++, g->seg_handle[off], off, sv[0], sv[1], sv[2], sv[3]);
                        }
                    }
                }
                {
                    static int g_dk_init = 0;
                    static const char *g_dk = NULL;
                    if (!g_dk_init) { g_dk = getenv("GCL6_DUMP_KERN"); g_dk_init = 1; }
                    const char *dk = g_dk;
                    if (dk && dk[0]) {
                        for (uint32_t di = off; di < off + g->seg_len[off] && di < g->count; di++) {
                            if (g->node_fn[di] && strstr(gcl_fn_name(g->node_fn[di]), dk)) {
                                GCL6_LAUNCH_EX *nx = &g->nodes[di];
                                fprintf(stderr, "[GDUMP] h=%u idx=%u %s pb=%u lmem=%u sh=%u g=(%u,%u,%u) b=(%u,%u,%u) regs=0x%x\n",
                                        dc->last_seg_handle, di, gcl_fn_name(g->node_fn[di]), nx->param_bytes, nx->lmem_bytes, nx->shared_bytes,
                                        nx->grid[0], nx->grid[1], nx->grid[2], nx->block[0], nx->block[1], nx->block[2], nx->regs);
                                for (uint32_t o = 0; o + 8 <= nx->param_bytes && o < 512; o += 8) {
                                    uint64_t q = 0, boff = 0; memcpy(&q, nx->params + o, 8);
                                    int is_ptr = (q >= 0x1000000000ULL && q < 0x10000000000ULL);
                                    gcl_drv_buf *mb = is_ptr ? find_buf_dev(q, g->dev, &boff) : NULL;
                                    if (is_ptr || o < 32) {
                                        fprintf(stderr, "  +%03u: 0x%016llx%s", o, (unsigned long long)q, is_ptr ? (mb ? " [MAPPED]" : " [UNMAPPED!]") : "");
                                        if (mb) fprintf(stderr, "(base=%llx len=%llx off=%llx)", (unsigned long long)mb->va, (unsigned long long)mb->len, (unsigned long long)boff);
                                        fprintf(stderr, "\n");
                                    }
                                }
                                }
                        }
                    }
                }
            }
            if (wf_on()) {
                for (uint32_t wi = off; wi < off + g->seg_len[off] && wi < g->count; wi++) {
                    if (g->node_fn[wi] && strstr(gcl_fn_name(g->node_fn[wi]), "wait_flag_ge")) {
                        uint64_t fv = 0; uint32_t fw = 0;
                        if (g->nodes[wi].param_bytes >= 12) {
                            memcpy(&fv, g->nodes[wi].params + 0, 8);
                            memcpy(&fw, g->nodes[wi].params + 8, 4);
                        }
                        g_wf_flag = fv; g_wf_want = fw;
                        void *fp = fv ? gcl_uva_for_device((CUdeviceptr)fv,4,g->dev) : NULL;
                        fprintf(stderr, "[WF-GL] gpu=%d h=%u idx=%u flag=%llx want=%u hp=%p cur=%u\n",
                                g->dev, g->seg_handle[off], wi, (unsigned long long)fv, fw, fp, fp ? *(volatile uint32_t *)fp : 0xDEADU);
                        fflush(stderr);
                    }
                }
            }
            int um_gr_done = 0;
            uint32_t um_gr_tag = 0U;
            static int g_no_um_graph = -1;
            static int g_no_k9_coalesce = -1;
            if (g_no_um_graph < 0) g_no_um_graph = ((gcl_env_flags() & GCL_ENV_NO_UM_GPFIFO) || getenv("GCL6_NO_UM_GRAPH")) ? 1 : 0;
            if (g_no_k9_coalesce < 0) g_no_k9_coalesce = getenv("GCL6_NO_K9_COALESCE") ? 1 : 0;
            uint32_t next_off = off + g->seg_len[off];
            gcl_rs_graph_lp_in lp_in;
            gcl_rs_graph_lp_out lp_out;
            lp_in.n_actions = g->seg_len[off];
            lp_in.seg_handle = g->seg_handle[off];
            lp_in.seg_start_qmd_va = g->seg_start_qmd_va[off];
            lp_in.seg_dag_push_va = g->seg_dag_push_va[off];
            lp_in.seg_dag_push_words = g->seg_dag_push_words[off];
            lp_in.um_push_bytes = dc->um.push_bytes;
            lp_in.flags = 0U;
            lp_in.pad = 0U;
            if (g_no_um_graph) lp_in.flags |= GCL_RS_GRAPH_LP_NO_UM_GRAPH;
            if (g_no_k9_coalesce) lp_in.flags |= GCL_RS_GRAPH_LP_NO_K9_COALESCE;
            if (dc->um_ready) lp_in.flags |= GCL_RS_GRAPH_LP_UM_READY;
            if (dc->um.push_va != 0ULL && dc->um.sem_va != 0ULL && dc->um.ring_va != 0ULL &&
                dc->um.userd_va != 0ULL && dc->um.doorbell_va != 0ULL) lp_in.flags |= GCL_RS_GRAPH_LP_UM_HANDLES_OK;
            memset(&lp_out, 0, sizeof(lp_out));
            gcl_cuda_rs_graph_plan_launch_path(&lp_in, &lp_out);
            int is_um_dag = (lp_out.is_um_dag != 0U);
            if (lp_out.path == GCL_RS_LAUNCH_PATH_UM_GRAPH_RING || lp_out.path == GCL_RS_LAUNCH_PATH_K9_DAG) {
                CRITICAL_SECTION *ucs = gcl_dev_um_cs(dc);
                if (ucs) EnterCriticalSection(ucs);
                volatile uint32_t *um_state = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
                if (um_state[3] == dc->um.userd_sel && (um_state[4] & 1U) == 0U && um_state[30] == 1U) {
                    volatile uint32_t *sem = (volatile uint32_t *)(uintptr_t)dc->um.sem_va;
                    uint64_t *ring = (uint64_t *)(uintptr_t)dc->um.ring_va;
                    if (dc->um_gr_ring_epoch != dc->um_epoch) {
                        memset(dc->um_gr_ring_tag, 0, sizeof(dc->um_gr_ring_tag));
                        dc->um_gr_ring_next = 0U;
                        dc->um_gr_ring_epoch = dc->um_epoch;
                    }
                    uint32_t gr_ring_cap = lp_out.gr_ring_cap;
                    uint32_t gr_ring_pg = lp_out.gr_ring_pg;
                    uint32_t rslot = dc->um_gr_ring_next & (gr_ring_cap - 1U);
                    int slot_ok = 1;
                    uint32_t seg_wt = (g->seg_last_epoch[off] == dc->um_epoch) ? g->seg_last_tag[off] : 0U;
                    if (slot_ok && dc->um_gr_ring_tag[rslot] != 0U) {
                        if (!gcl_um_spin_wait_sem(sem, dc->um_gr_ring_tag[rslot], 3000ULL)) {
                            slot_ok = 0;
                        }
                    }
                    if (slot_ok) {
                        uint32_t ce2_pend = um_state[17];
                        uint32_t ce2_synced = um_state[18];
                        int ce2_need = (ce2_pend != 0U && (int32_t)(ce2_pend - ce2_synced) > 0);
                        uint32_t prev_tag = um_state[0];
                        uint32_t tag = prev_tag + 1U;
                        uint32_t next_put = um_state[1] & 511U;
                        const uint64_t va_sem = 0x8040400000ULL + 12ULL * 4096ULL;
                        if (!tag) {
                            tag = 1U;
                            *sem = 0U;
                            memset(dc->um_gr_ring_tag, 0, sizeof(dc->um_gr_ring_tag));
                        }
                        uint32_t *gslot = (uint32_t *)((uint8_t *)(uintptr_t)dc->um.push_va + (size_t)gr_ring_pg * 4096U + (size_t)rslot * 128U);
                        uint64_t va_slot = 0x8040400000ULL + (208ULL + (uint64_t)gr_ring_pg) * 4096ULL + (uint64_t)rslot * 128ULL;
                        uint32_t gnw = 0U;
                        uint32_t gpu_wait_tag = 0U;
                        if (um_state[31] == 0U && prev_tag != 0U && tag != 1U) gpu_wait_tag = prev_tag;
                        if (seg_wt != 0U && tag != 1U && (!gpu_wait_tag || (int32_t)(seg_wt - gpu_wait_tag) > 0)) gpu_wait_tag = seg_wt;
                        if (gpu_wait_tag != 0U && (int32_t)(*sem - gpu_wait_tag) < 0) {
                            gnw += (uint32_t)gcl_cuda_rs_pb_emit_sem_execute(gslot + gnw, 32U - gnw, va_sem, gpu_wait_tag, 0x00000003U);
                        }
                        if (ce2_need && (int32_t)(*(volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x380) - ce2_pend) < 0) {
                            gnw += (uint32_t)gcl_cuda_rs_pb_emit_sem_execute(gslot + gnw, 32U - gnw, va_sem + 0x380ULL, ce2_pend, 0x00001003U);
                            um_state[18] = ce2_pend;
                        } else if (ce2_need) {
                            um_state[18] = ce2_pend;
                        }
                        gcl_rs_k9_seg_in k9_segs[64];
                        uint32_t k9_n = 0U;
                        uint32_t k9_end = off + g->seg_len[off];
                        if (lp_out.path == GCL_RS_LAUNCH_PATH_K9_DAG && tag > 1U) {
                            uint32_t max_k9 = lp_out.max_k9;
                            uint32_t cur = off;
                            while (k9_n < max_k9 && cur < g->count && !g->disabled[cur] &&
                                   g->seg_handle[cur] && !g->seg_dirty[cur] &&
                                   g->seg_dag_push_va[cur] != 0ULL && g->seg_dag_push_words[cur] > 0U) {
                                uint32_t after = cur + g->seg_len[cur];
                                uint32_t k9_idx = 0xFFFFFFFFU;
                                uint32_t nxt_cur = after;
                                if (after < g->count && !g->disabled[after] && g->aux[after].kind == 9) {
                                    gcl_drv_event *ev = (gcl_drv_event *)(uintptr_t)g->aux[after].dst;
                                    if (ev && ev->dev == g->dev && (ev->flags & 2U) != 0U && !ev->ipc_ev) {
                                        k9_idx = after;
                                        nxt_cur = after + 1U;
                                    }
                                }
                                k9_segs[k9_n].seg_off = cur;
                                k9_segs[k9_n].push_words = g->seg_dag_push_words[cur];
                                k9_segs[k9_n].push_va = g->seg_dag_push_va[cur];
                                k9_segs[k9_n].k9_idx = k9_idx;
                                k9_segs[k9_n]._pad = 0U;
                                k9_n++;
                                k9_end = nxt_cur;
                                if (k9_idx == 0xFFFFFFFFU) break;
                                cur = nxt_cur;
                            }
                        }
                        if (k9_n >= 2U) {
                            /* Ensure all ring slots and prior segment tags in the chain are free */
                            uint32_t max_wt = 0U;
                            for (uint32_t ci = 0; ci < k9_n; ci++) {
                                uint32_t cs = (rslot + ci) & (gr_ring_cap - 1U);
                                uint32_t rw = dc->um_gr_ring_tag[cs];
                                if (rw && (!max_wt || (int32_t)(rw - max_wt) > 0)) max_wt = rw;
                                uint32_t so = k9_segs[ci].seg_off;
                                uint32_t sw = (g->seg_last_epoch[so] == dc->um_epoch) ? g->seg_last_tag[so] : 0U;
                                if (sw && (!gpu_wait_tag || (int32_t)(sw - gpu_wait_tag) > 0)) gpu_wait_tag = sw;
                            }
                            if (max_wt && (int32_t)(*sem - max_wt) < 0) {
                                if (!gcl_um_spin_wait_sem(sem, max_wt, 3000ULL)) {
                                    k9_n = 0U;
                                }
                            }
                            if (k9_n >= 2U) {
                                uint32_t out_tags[64], out_rslots[64];
                                gcl_rs_k9_emit_out eres;
                                memset(&eres, 0, sizeof(eres));
                                if (gpu_wait_tag != 0U && gnw == 0U && (int32_t)(*sem - gpu_wait_tag) < 0) {
                                    gnw += (uint32_t)gcl_cuda_rs_pb_emit_sem_execute(gslot + gnw, 32U - gnw, va_sem, gpu_wait_tag, 0x00000003U);
                                }
                                if (gnw > 0U) {
                                    gcl_um_stage_gpfifo_entry_locked(dc, &next_put, va_slot, gnw);
                                }
                                uint32_t *gslot_base_cpu = (uint32_t *)((uint8_t *)(uintptr_t)dc->um.push_va + (size_t)gr_ring_pg * 4096U);
                                uint64_t gslot_base_va = 0x8040400000ULL + (208ULL + (uint64_t)gr_ring_pg) * 4096ULL;
                                if (gcl_cuda_rs_dag_emit_k9_chain(
                                        k9_segs, k9_n, prev_tag, next_put, rslot, gr_ring_cap,
                                        va_sem, gslot_base_va, gslot_base_cpu, ring,
                                        out_tags, out_rslots, &eres) && eres.emitted == k9_n) {
                                    uint32_t ce2_snap = um_state[17];
                                    um_state[0] = eres.new_tag;
                                    um_state[8] = eres.new_tag;
                                    um_state[31] = 1U;
                                    gcl_um_ring_doorbell_locked(dc, eres.new_put);
                                    for (uint32_t ci = 0; ci < k9_n; ci++) {
                                        uint32_t so = k9_segs[ci].seg_off;
                                        g->seg_last_tag[so] = out_tags[ci];
                                        g->seg_last_epoch[so] = dc->um_epoch;
                                        dc->um_gr_ring_tag[out_rslots[ci]] = out_tags[ci];
                                        if (k9_segs[ci].k9_idx != 0xFFFFFFFFU) {
                                            gcl_drv_event *ev = (gcl_drv_event *)(uintptr_t)g->aux[k9_segs[ci].k9_idx].dst;
                                            ++ev->generation;
                                            ev->um_epoch = dc->um_epoch;
                                            ev->complete = 0;
                                            ev->gr_tag = out_tags[ci];
                                            ev->ce_tag = ce2_snap;
                                            ev->capture_id = 0;
                                            ev->stream = (uint64_t)(uintptr_t)hStream;
                                            ev->host_pending_ptr = NULL;
                                            ev->recorded = 1;
                                        }
                                    }
                                    dc->um_gr_ring_next = eres.new_rslot;
                                    dc->um_dirty = 1;
                                    um_gr_tag = eres.new_tag;
                                    um_gr_done = 1;
                                    next_off = k9_end;
                                    if (qpc_prof_on()) InterlockedIncrement64(&g_qp_gl_um_dag);
                                }
                            }
                        }
                        if (!um_gr_done) {
                            if (is_um_dag) {
                                if (gnw > 0U) {
                                    gcl_um_stage_gpfifo_entry_locked(dc, &next_put, va_slot, gnw);
                                }
                                gcl_um_stage_gpfifo_entry_locked(dc, &next_put, g->seg_dag_push_va[off], g->seg_dag_push_words[off]);
                                gcl_cuda_rs_pb_emit_sem_execute(gslot + 16, 16U, va_sem, tag, 0x00100001U);
                                um_state[0] = tag;
                                um_state[1] = next_put;
                                um_state[8] = tag;
                                um_state[31] = 1U;
                                gcl_um_submit_gpfifo_entry_locked(dc, va_slot + 64ULL, 6U);
                            } else {
                                gnw += (uint32_t)gcl_cuda_rs_pb_emit_pcas2_launch(gslot + gnw, 32U - gnw, g->seg_start_qmd_va[off], va_sem, tag, 0x00100001U);
                                um_state[0] = tag;
                                um_state[8] = tag;
                                um_state[31] = 1U;
                                gcl_um_submit_gpfifo_entry_locked(dc, va_slot, gnw);
                            }
                            g->seg_last_tag[off] = tag;
                            g->seg_last_epoch[off] = dc->um_epoch;
                            dc->um_gr_ring_tag[rslot] = tag;
                            dc->um_gr_ring_next = (rslot + 1U) & (gr_ring_cap - 1U);
                            dc->um_dirty = 1;
                            um_gr_tag = tag;
                            um_gr_done = 1;
                            if (qpc_prof_on()) InterlockedIncrement64(is_um_dag ? &g_qp_gl_um_dag : &g_qp_gl_um_lin);
                        }
                    }
                }
                if (ucs) LeaveCriticalSection(ucs);
            }
            if (!um_gr_done) {
                            uint64_t pq[8] = { GCL6_MAGIC, GCL6_OP_GRAPH_EXEC, (uint64_t)g->seg_handle[off], 0, 0,0,0,0 };
                uint64_t pr[8] = { 0 };
                GCL6_REQ_PKT pkt = { 0 };
                DWORD pret = 0;
                pkt.hdr_ptr = (uint64_t)(uintptr_t)pq;
                pkt.hdr_bytes = sizeof(pq);
                pkt.rep_ptr = (uint64_t)(uintptr_t)pr;
                pkt.rep_bytes = sizeof(pr);
                if (!gcl_ioctl(dc->h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &pret, NULL) || pr[2] != 0) {
                    DWORD gle = GetLastError();
                    dump_hang_diag(dc->h, "GEXEC");
                    fprintf(stderr, "[nvcuda] graphExec fail h=%u prev_h=%u off=%u/%u gle=%lu\n",
                            g->seg_handle[off], prev_seg_handle, off, g->count, (unsigned long)gle);
                    fflush(stderr);
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                    return CUDA_ERROR_UNKNOWN;
                }
                um_gr_tag = (uint32_t)pr[3];
                if (qpc_prof_on()) InterlockedIncrement64(&g_qp_gl_ioctl);
            }
            dc->hw_pending = 1;
            dc->pending_tag = um_gr_tag;
            gcl_stream_mark_gr(hStream, dc->um_epoch, um_gr_tag);
            dc->nb_graph_tag = gcl_stream_is_nb_raw(hStream) ? dc->pending_tag : 0U;
            dc->nb_graph_stream = (uint64_t)(uintptr_t)hStream;
            dc->nb_graph_epoch = dc->um_epoch;
            dc->ce_upload_stream = 0;
            if (g->peer_write_dev_mask) {
                for (int pd = 0; pd < g_ndevs && pd < 64; pd++) {
                    if (g->peer_write_dev_mask & (1ULL << pd)) {
                        g_devs[pd].um_dirty = 1;
                        if (g_devs[pd].um_ready && g_devs[pd].um.sem_va) {
                            volatile uint32_t *dust = (volatile uint32_t *)(uintptr_t)(g_devs[pd].um.sem_va + 0x100);
                            InterlockedOr((volatile LONG *)&dust[4], 2);
                        }
                    }
                }
            }
            if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
            const gcl_graph_aux *tail = &g->aux[g->count-1];
            if (tail->orig_kind == 2 && next_off == g->count) {
                LONG64 qp_tt0 = qpc_prof_on() ? qp_now() : 0;
                g_qp_sync_bkt = QP_SYNC_GRAPH_TAIL;
                CUresult read_rc = sync_dev_hw(g->dev);
                if (read_rc == CUDA_SUCCESS) {
                    MemoryBarrier();
                    __try { memcpy((void *)(uintptr_t)tail->dst,dc->graph_read_host,tail->len); }
                    __except(EXCEPTION_EXECUTE_HANDLER) { read_rc=CUDA_ERROR_INVALID_VALUE; }
                }
                if (qp_tt0) {
                    InterlockedIncrement64(&g_qp_gl_tail_cnt);
                    InterlockedAdd64(&g_qp_gl_tail_ticks, qp_now() - qp_tt0);
                }
                if (read_rc != CUDA_SUCCESS) return read_rc;
            }
            gp_seg++;
            off = next_off;
            continue;
        }
        uint32_t avail = g->count - off;
        if (avail > gcap) avail = gcap;
        gcl_rs_graph_node_meta rwin[GCL_MAX_BATCH];
        for (uint32_t wi = 0; wi < avail; wi++) {
            uint32_t gi = off + wi;
            rwin[wi].kind = g->aux[gi].kind;
            rwin[wi].disabled = g->disabled[gi];
            rwin[wi].stream_idx = g->node_stream[gi];
            rwin[wi].dev_idx = (uint8_t)g->dev;
            rwin[wi].seg_handle = g->seg_handle[gi];
        }
        int um_ring_ready = (dc->um_ready && dc->um.push_va != 0ULL &&
                             dc->um.push_bytes >= 8192U &&
                             dc->um.cb_bytes >= (64U * 8192U) &&
                             dc->um.qmd_bytes >= (64U * 4096U)) ? 1 : 0;
        uint32_t rflags = 0U;
        if (um_ring_ready) rflags |= GCL_RS_REPLAY_FLG_UM_RING_READY;
        if (gcl_env_flags() & GCL_ENV_NO_UM_GPFIFO) rflags |= GCL_RS_REPLAY_FLG_NO_UM_GPFIFO;
        if (gcl_env_flags() & GCL_ENV_INK_WATCH) rflags |= GCL_RS_REPLAY_FLG_INK_WATCH;
        gcl_rs_graph_replay_plan rplan;
        memset(&rplan, 0, sizeof(rplan));
        gcl_cuda_rs_graph_plan_replay_run_ex(rwin, (size_t)avail, off, g->count, gcap, rflags, &rplan);
        uint32_t chunk = rplan.run_len ? rplan.run_len : 1U;
        dc->last_kern_fn = g->node_fn[off];
        int use_dev_cs = dc->dev_cs_init;
        if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
        /* The host may have to signal a running kernel after GraphLaunch
         * returns. FAST blocks until completion. Use a tagged asynchronous
         * submission for the final run, even for one kernel. */
        int async_tail = (int)rplan.async_tail;
        if (rplan.exec_mode == GCL_RS_REPLAY_MODE_UM_SINGLE) {
            gp_k1++;
            CUfunction fnh = g->node_fn[off];
            gcl_rs_func_info fn;
            memset(&fn, 0, sizeof(fn));
            uint32_t pid_d = 0U;
            uint64_t cva_d = 0ULL, cb2_d = 0ULL;
            gcl_rs_mod_dev_const dc_mod;
            memset(&dc_mod, 0, sizeof(dc_mod));
            int has_fn = (fnh && gcl_cuda_rs_mod_func_get_info((uint64_t)(uintptr_t)fnh, &fn) == CUDA_SUCCESS);
            if (has_fn) {
                (void)gcl_cuda_rs_mod_func_get_loaded_dev((uint64_t)(uintptr_t)fnh, g->dev, &pid_d, &cva_d, &cb2_d);
                if (fn.mod_handle) (void)gcl_cuda_rs_mod_get_dev_const(fn.mod_handle, g->dev, &dc_mod);
            }
            if (dc->nbatch) {
                CUresult fr = flush_dev_batch_impl(g->dev);
                if (fr != CUDA_SUCCESS) {
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                    return fr;
                }
            }
            dc->batch[0] = g->nodes[off];
            dc->batch_code_va[0] = cva_d;
            dc->batch_code_bytes[0] = has_fn ? (uint32_t)fn.text_sz : 0U;
            dc->batch_cb2_va[0] = cb2_d;
            dc->batch_cb2_sz[0] = has_fn ? (uint32_t)fn.c2_sz : 0U;
            dc->batch_cb3_va[0] = dc_mod.cb3_va;
            dc->batch_cb3_sz[0] = dc_mod.cb3_va ? (uint32_t)dc_mod.cb3_sz : 0U;
            dc->batch_cb4_va[0] = dc_mod.cb4_va;
            dc->batch_cb4_sz[0] = dc_mod.cb4_va ? (uint32_t)dc_mod.cb4_sz : 0U;
            dc->batch_stream[0] = hStream;
            dc->batch_ext_cb_va[0] = 0ULL;
            dc->batch_ext_cb_sz[0] = 0U;
            dc->batch_ext_cb_slot[0] = -1;
            dc->nbatch = 1U;
            InterlockedIncrement(&g_any_batch);
            if (async_tail) dc->um_dirty = 1;
            CUresult um_rc = flush_dev_batch_impl(g->dev);
            if (um_rc != CUDA_SUCCESS) {
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                return um_rc;
            }
            if (dc->hw_pending && dc->pending_tag) {
                gcl_stream_mark_gr(hStream, dc->um_epoch, dc->pending_tag);
                dc->nb_graph_tag = gcl_stream_is_nb_raw(hStream) ? dc->pending_tag : 0U;
                dc->nb_graph_stream = (uint64_t)(uintptr_t)hStream;
                dc->nb_graph_epoch = dc->um_epoch;
                dc->ce_upload_stream = 0;
            }
        } else if (rplan.exec_mode == GCL_RS_REPLAY_MODE_FAST_SINGLE) {
            gp_k1++;
            if (!gcl_ioctl(dc->h, IOCTL_GCL6_LAUNCH_FAST,
                                 &g->nodes[off], sizeof(GCL6_LAUNCH_EX),
                                 NULL, 0, &ret, NULL)) {
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                dump_hang_diag(dc->h, "FAST");
                fprintf(stderr, "[nvcuda] graphLaunch FAST fail off=%u/%u pid=%u name=%s g=%u,%u,%u b=%u,%u,%u regs=%u lmem=%u sh=%u pb=%u gle=%lu\n",
                        off, g->count, g->nodes[off].prog_id, g->node_fn[off] ? gcl_fn_name(g->node_fn[off]) : "?",
                        g->nodes[off].grid[0], g->nodes[off].grid[1], g->nodes[off].grid[2],
                        g->nodes[off].block[0], g->nodes[off].block[1], g->nodes[off].block[2],
                        g->nodes[off].regs, g->nodes[off].lmem_bytes, g->nodes[off].shared_bytes, g->nodes[off].param_bytes,
                        (unsigned long)GetLastError());
                if (gcl_env_flags() & GCL_ENV_INK_WATCH) {
                    uint64_t p0 = 0, p1 = 0, p2 = 0;
                    if (g->nodes[off].param_bytes >= 24) {
                        memcpy(&p0, g->nodes[off].params + 0, 8);
                        memcpy(&p1, g->nodes[off].params + 8, 8);
                        memcpy(&p2, g->nodes[off].params + 16, 8);
                    }
                    fprintf(stderr, "[WATCH] fail p0=%llx p1=%llx p2=%llx\n",
                            (unsigned long long)p0, (unsigned long long)p1, (unsigned long long)p2);
                    for (uint32_t k = 0; k <= off && k < g->count; k++) {
                        if (g->aux[k].kind != 0) {
                            fprintf(stderr, "[WATCH]  [%u] AUX k=%u dst=%llx src=%llx len=%zu sp=%u dp=%u w=%u h=%u\n",
                                    k, g->aux[k].kind, (unsigned long long)g->aux[k].dst, (unsigned long long)g->aux[k].src,
                                    g->aux[k].len, g->aux[k].sp, g->aux[k].dp, g->aux[k].w, g->aux[k].h);
                        } else {
                            uint64_t q0=0,q1=0,q2=0;
                            if (g->nodes[k].param_bytes >= 24) {
                                memcpy(&q0, g->nodes[k].params + 0, 8);
                                memcpy(&q1, g->nodes[k].params + 8, 8);
                                memcpy(&q2, g->nodes[k].params + 16, 8);
                            }
                            fprintf(stderr, "[WATCH]  [%u] K %s g=%u,%u b=%u q0=%llx q1=%llx q2=%llx\n",
                                    k, g->node_fn[k] ? gcl_fn_name(g->node_fn[k]) : "?",
                                    g->nodes[k].grid[0], g->nodes[k].grid[1], g->nodes[k].block[0],
                                    (unsigned long long)q0, (unsigned long long)q1, (unsigned long long)q2);
                        }
                    }
                    uint32_t hbuf[4] = {0};
                    if (p1 && cuMemcpyDtoH_v2(hbuf, (CUdeviceptr)p1, sizeof(hbuf)) == CUDA_SUCCESS) {
                        fprintf(stderr, "[WATCH]  *(p1)=%08x %08x %08x %08x\n", hbuf[0], hbuf[1], hbuf[2], hbuf[3]);
                    }
                }
                {
                    uint64_t pq[8] = { GCL6_MAGIC, GCL6_OP_HW_STATUS, 0,0,0,0,0,0 };
                    uint64_t pr[8] = {0};
                    GCL6_REQ_PKT pkt = {0};
                    DWORD pret = 0;
                    pkt.hdr_ptr = (uint64_t)(uintptr_t)pq; pkt.hdr_bytes = sizeof(pq);
                    pkt.rep_ptr = (uint64_t)(uintptr_t)pr; pkt.rep_bytes = sizeof(pr);
                    if (gcl_ioctl(dc->h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &pret, NULL)) {
                        fprintf(stderr, "[nvcuda]   HW_STATUS rc=%d sem=%llu get=%llu put=%llu exc=%08llx st=%08llx taddr=%08llx tdata=%08llx\n",
                                (int)(uint32_t)pr[3],
                                (unsigned long long)(uint32_t)pr[4],
                                (unsigned long long)(pr[4] >> 32),
                                (unsigned long long)(uint32_t)pr[5],
                                (unsigned long long)(uint32_t)pr[6],
                                (unsigned long long)(pr[6] >> 32),
                                (unsigned long long)(uint32_t)pr[7],
                                (unsigned long long)(pr[7] >> 32));
                    }
                }
                fflush(stderr);
                return CUDA_ERROR_UNKNOWN;
            }
        } else {
                    GCL6_LAUNCH_BATCH b;
            memset(&b, 0, sizeof(b));
            b.magic = GCL6_MAGIC;
            b.count = chunk;
            b.pad = async_tail ? 0U : GCL6_LAUNCH_BATCH_SYNC;
            b.items_ptr = (uint64_t)(uintptr_t)&g->nodes[off];
            if (!gcl_ioctl(dc->h, IOCTL_GCL6_LAUNCH_BATCH, &b, sizeof(b), &b, sizeof(b), &ret, NULL)) {
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                DWORD gle = GetLastError();
                dump_hang_diag(dc->h, "GBATCH");
                fprintf(stderr, "[nvcuda] graphLaunch BATCH fail off=%u/%u chunk=%u gle=%lu\n",
                        off, g->count, chunk, (unsigned long)gle);
                for (uint32_t di = 0; di < chunk && di < 16U; di++) {
                    const GCL6_LAUNCH_EX *nx = &g->nodes[off + di];
                    fprintf(stderr, "  [%u] pid=%u %s g=(%u,%u,%u) b=(%u,%u,%u) regs=0x%x sh=%u lm=%u pb=%u\n",
                            off + di, nx->prog_id, g->node_fn[off + di] ? gcl_fn_name(g->node_fn[off + di]) : "?",
                            nx->grid[0], nx->grid[1], nx->grid[2], nx->block[0], nx->block[1], nx->block[2],
                            nx->regs, nx->shared_bytes, nx->lmem_bytes, nx->param_bytes);
                    for (uint32_t o = 0; o + 8 <= nx->param_bytes && o < 128; o += 8) {
                        uint64_t q = 0, boff = 0; memcpy(&q, nx->params + o, 8);
                        if (q >= 0x1000000000ULL && q < 0x100000000000ULL) {
                            gcl_drv_buf *mb = find_buf_dev(q, g->dev, &boff);
                            fprintf(stderr, "      +%03u: 0x%llx %s\n", o, (unsigned long long)q, mb ? "[OK]" : "[UNMAPPED!]");
                        }
                    }
                }
                fflush(stderr);
                return CUDA_ERROR_UNKNOWN;
            }
            if (async_tail) {
                dc->um_dirty = 1;
                dc->hw_pending = 1;
                dc->pending_tag = (uint32_t)b.rep[3];
                gcl_stream_mark_gr(hStream, dc->um_epoch, dc->pending_tag);
                dc->nb_graph_tag = gcl_stream_is_nb_raw(hStream) ? dc->pending_tag : 0U;
                dc->nb_graph_stream = (uint64_t)(uintptr_t)hStream;
                dc->nb_graph_epoch = dc->um_epoch;
                dc->ce_upload_stream = 0;
            }
            NLOG("[nvcuda] graphLaunch BATCH dev=%d cnt=%u pid=0x%x async=%d rep3=%u um_epoch=%llu stream=%p nb=%d\n",
                 g->dev, chunk, g->nodes[off].prog_id, async_tail, (uint32_t)b.rep[3],
                 (unsigned long long)dc->um_epoch, (void *)hStream, gcl_stream_is_nb_raw(hStream));
        }
        if (g->peer_write_dev_mask) {
            for (int pd = 0; pd < g_ndevs && pd < 64; pd++) {
                if (g->peer_write_dev_mask & (1ULL << pd)) {
                    g_devs[pd].um_dirty = 1;
                    if (g_devs[pd].um_ready && g_devs[pd].um.sem_va) {
                        volatile uint32_t *dust = (volatile uint32_t *)(uintptr_t)(g_devs[pd].um.sem_va + 0x100);
                        InterlockedOr((volatile LONG *)&dust[4], 2);
                    }
                }
            }
        }
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        off += chunk;
        gp_kb++;
    }
    if (gprof) {
        ULONGLONG now = GetTickCount64();
        LONG64 prev = InterlockedExchange64(&g_gp_last_end, (LONG64)now);
        LONG64 qc = InterlockedExchange64(&g_gp_qcalls, 0);
        LONG64 sm = InterlockedExchange64(&g_gp_sync_ms, 0);
        fprintf(stderr, "[gprof] count=%u seg=%u aux=%u k1=%u kb=%u launch_ms=%llu gap_ms=%lld q=%lld sync_ms=%lld h2d=(uva=%lld,mdl=%lld,bat=%lld,%lldms)\n",
                g->count, gp_seg, gp_aux, gp_k1, gp_kb,
                (unsigned long long)(now - gp_t0),
                prev ? ((LONG64)gp_t0 - prev) : 0LL, qc, sm,
                InterlockedExchange64(&g_gp_h2d_uva, 0),
                InterlockedExchange64(&g_gp_h2d_mdl, 0),
                InterlockedExchange64(&g_gp_h2d_batch, 0),
                InterlockedExchange64(&g_gp_h2d_ms, 0));
        fflush(stderr);
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamBeginCapture_v2(CUstream hStream, int mode) {
    gcl_rs_graph_capture_mode_plan cplan;
    if (!gcl_cuda_rs_graph_validate_capture_mode(
            GCL_RS_CAP_OP_BEGIN, (uint32_t)g_capturing, mode, 1, 0, 1, &cplan))
        return CUDA_ERROR_INVALID_VALUE;
    if (cplan.cuda_rc != CUDA_SUCCESS) return (CUresult)cplan.cuda_rc;
    uint64_t cap_id = 0ULL;
    CUresult crc = (CUresult)gcl_cuda_rs_stream_begin_capture((uint64_t)(uintptr_t)hStream, mode, &cap_id);
    if (crc != CUDA_SUCCESS) return crc;
    g_capture_id = cap_id ? cap_id : (uint64_t)InterlockedIncrement64(&g_capture_seq);
    g_capturing = (int)cplan.next_state;
    g_cap_ev_rec = 0; g_cap_ev_wait = 0; g_cap_nstreams = 0;
    for (int i = 0; i < 32; ++i) { g_cap_stream_last[i] = -1; g_cap_stream_xdep[i] = -1; }
    gcl_cap_track_stream(hStream);
    if (g_cap_graph && g_cap_owns_graph) {
        if (g_cap_graph->meta && InterlockedDecrement(&g_cap_graph->meta->refcnt) == 0) free(g_cap_graph->meta);
        gcl_graph_free_aux_owned(g_cap_graph);
        free(g_cap_graph);
    }
    g_cap_owns_graph = 0;
    g_cap_graph = gcl_graph_storage(NULL, 0);
    if (!g_cap_graph) { (void)gcl_cuda_rs_stream_invalidate_capture((uint64_t)(uintptr_t)hStream); (void)gcl_cuda_rs_stream_end_capture((uint64_t)(uintptr_t)hStream); g_capturing = 0; return CUDA_ERROR_OUT_OF_MEMORY; }
    g_cap_graph->meta = (gcl_graph_meta *)calloc(1, sizeof(*g_cap_graph->meta));
    if (!g_cap_graph->meta) { (void)gcl_cuda_rs_stream_invalidate_capture((uint64_t)(uintptr_t)hStream); (void)gcl_cuda_rs_stream_end_capture((uint64_t)(uintptr_t)hStream); free(g_cap_graph); g_cap_graph = NULL; g_capturing = 0; return CUDA_ERROR_OUT_OF_MEMORY; }
    g_cap_graph->meta->refcnt = 1;
    g_cap_owns_graph = 1;
    memset(g_cap_graph->node_seg_start, 0xFF, sizeof(g_cap_graph->node_seg_start));
    g_cap_graph->dev = g_cur_dev;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamBeginCapture(CUstream hStream, int mode) { return cuStreamBeginCapture_v2(hStream, mode); }
DLLEXPORT CUresult cuStreamEndCapture(CUstream hStream, CUgraph *phGraph) {
    int stream_ok = (g_cap_nstreams != 0U && (uintptr_t)hStream == g_cap_streams[0]) ? 1 : 0;
    int has_graph = (phGraph != NULL && g_cap_graph != NULL) ? 1 : 0;
    gcl_rs_graph_capture_mode_plan cplan;
    if (!gcl_cuda_rs_graph_validate_capture_mode(
            GCL_RS_CAP_OP_END, (uint32_t)g_capturing, 0, stream_ok, stream_ok, has_graph, &cplan))
        return CUDA_ERROR_INVALID_VALUE;
    if (cplan.cuda_rc != CUDA_SUCCESS) return (CUresult)cplan.cuda_rc;
    (void)gcl_cuda_rs_stream_end_capture((uint64_t)(uintptr_t)hStream);
    if (gcl_graph_prof_on() && g_cap_graph->count >= 16) {
        uint32_t max_smem = 0, max_lmem = 0, max_regs = 0;
        for (uint32_t i = 0; i < g_cap_graph->count; ++i) {
            if (g_cap_graph->aux[i].kind != 0) continue;
            if (g_cap_graph->nodes[i].shared_bytes > max_smem) max_smem = g_cap_graph->nodes[i].shared_bytes;
            if (g_cap_graph->nodes[i].lmem_bytes > max_lmem) max_lmem = g_cap_graph->nodes[i].lmem_bytes;
            if ((g_cap_graph->nodes[i].regs & 0xFFU) > max_regs) max_regs = g_cap_graph->nodes[i].regs & 0xFFU;
        }
        fprintf(stderr, "[GCL-CAP] nodes=%u streams=%u ev_rec=%u ev_wait=%u max_smem=%u max_lmem=%u max_regs=%u\n",
                g_cap_graph->count, g_cap_nstreams, g_cap_ev_rec, g_cap_ev_wait, max_smem, max_lmem, max_regs);
        uint32_t cap_max = 40U;
        { const char *cm = getenv("GCL6_CAP_MAX"); if (cm && atoi(cm) > 0) cap_max = (uint32_t)atoi(cm); }
        uint32_t show = g_cap_graph->count < cap_max ? g_cap_graph->count : cap_max;
        for (uint32_t i = 0; i < show; ++i) {
            if (g_cap_graph->aux[i].kind != 0) {
                fprintf(stderr, "  [%u] AUX kind=%u len=%llu\n", i, g_cap_graph->aux[i].kind, (unsigned long long)g_cap_graph->aux[i].len);
            } else {
                const GCL6_LAUNCH_EX *n = &g_cap_graph->nodes[i];
                const char *nm = g_cap_graph->node_fn[i] ? gcl_fn_name(g_cap_graph->node_fn[i]) : "?";
                fprintf(stderr, "  [%u] s=%u %s grid=(%u,%u,%u) blk=(%u,%u,%u) smem=%u lmem=%u regs=%u\n",
                        i, g_cap_node_sidx[i], nm, n->grid[0], n->grid[1], n->grid[2], n->block[0], n->block[1], n->block[2],
                        n->shared_bytes, n->lmem_bytes, n->regs);
            }
        }
        fflush(stderr);
    }
    *phGraph = g_cap_graph;
    g_cap_graph = NULL;
    g_cap_owns_graph = 0;
    g_capturing = 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamIsCapturing(CUstream hStream, int *captureStatus) {
    gcl_rs_graph_capture_mode_plan cplan;
    if (!gcl_cuda_rs_graph_validate_capture_mode(
            GCL_RS_CAP_OP_QUERY, (uint32_t)g_capturing, 0, 0, gcl_is_capturing(hStream), 0, &cplan))
        return CUDA_ERROR_INVALID_VALUE;
    if (captureStatus) *captureStatus = (int)cplan.capture_status;
    return (CUresult)cplan.cuda_rc;
}
DLLEXPORT CUresult cuStreamWaitEvent(CUstream hStream, CUevent hEvent, unsigned int Flags) {
    if (Flags & ~1U) return CUDA_ERROR_INVALID_VALUE;
    if (!hEvent) return CUDA_ERROR_INVALID_VALUE;
    if (gcl_is_capturing(hStream) && (Flags & 1U)) {
        /* CU_EVENT_WAIT_EXTERNAL: emit a real graph EVENT_WAIT node (kind=10). */
        int wdev = gcl_stream_dev(hStream);
        if (!g_cap_graph || g_cap_graph->count >= GCL_MAX_GRAPH_NODES)
            return CUDA_ERROR_OUT_OF_MEMORY;
        gcl_capture_push_aux(10, 0, (uint64_t)(uintptr_t)hEvent, 0, 0, wdev, hStream);
        g_cap_ev_wait++;
        return CUDA_SUCCESS;
    }
    if (g_capturing && ((gcl_drv_event *)hEvent)->capture_id == g_capture_id) {
        if (g_cap_nstreams >= 32 && !gcl_is_capturing(hStream)) return CUDA_ERROR_NOT_SUPPORTED;
        uint8_t si = gcl_cap_track_stream(hStream);
        int32_t evn = (((gcl_drv_event *)hEvent)->cap_node_plus1 - 1);
        if (evn >= 0 && evn > g_cap_stream_xdep[si]) g_cap_stream_xdep[si] = evn;
        g_cap_ev_wait++;
        return CUDA_SUCCESS;
    }
    gcl_drv_event *ev=(gcl_drv_event*)hEvent;
    int dev=gcl_stream_dev(hStream);
    if (!ev->ipc_ev && ev->recorded && ev->dev == dev && ev->host_pending_ptr &&
        InterlockedCompareExchange(ev->host_pending_ptr, 0, 0) > 0) {
        if (gcl_is_stream(hStream)) {
            (void)gcl_cuda_rs_stream_set_wait_pending((uint64_t)(uintptr_t)hStream, (uint64_t)(uintptr_t)ev->host_pending_ptr);
            return CUDA_SUCCESS;
        }
        return cuEventSynchronize(hEvent);
    }
    uint32_t ew_flags = GCL_RS_EV_IN_VALID_HANDLE;
    if (ev->recorded) ew_flags |= GCL_RS_EV_IN_RECORDED;
    if (ev->complete) ew_flags |= GCL_RS_EV_IN_COMPLETE;
    if (ev->stream == (uint64_t)(uintptr_t)hStream) ew_flags |= GCL_RS_EV_IN_SAME_STREAM;
    if (ev->ipc_ev) ew_flags |= GCL_RS_EV_IN_HAS_IPC;
    if (ev->host_pending_ptr) ew_flags |= GCL_RS_EV_IN_HAS_HOST_PENDING;
    if (ev->ce_tag) ew_flags |= GCL_RS_EV_IN_HAS_CE_TAG;
    if (ev->recorded && !ev->ipc_ev && !ev->host_pending_ptr && !ev->complete &&
        ev->dev >= 0 && ev->dev < g_ndevs) {
        gcl_drv_dev *pdc = &g_devs[ev->dev];
        if (pdc->um_ready && pdc->um_epoch == ev->um_epoch && pdc->um.sem_va) {
            volatile uint32_t *psem = (volatile uint32_t *)(uintptr_t)pdc->um.sem_va;
            if (!ev->gr_tag || (int32_t)(*psem - ev->gr_tag) >= 0) ew_flags |= GCL_RS_EV_IN_GR_DONE;
            if (!ev->ce_tag || (int32_t)(psem[0x380/4] - ev->ce_tag) >= 0) ew_flags |= GCL_RS_EV_IN_CE_DONE;
        }
    }
    if (ev->peer_sem_valid && dev >= 0 && dev < g_ndevs && ev->dev != dev) {
        ew_flags |= GCL_RS_EV_IN_PEER_SEM_VALID;
        if (g_peer_sem_cpu && (int32_t)(g_peer_sem_cpu[ev->dev * 16] - ev->peer_sem_seq) >= 0) {
            ew_flags |= GCL_RS_EV_IN_PEER_SEM_SIGNALED;
        } else {
            ensure_um_doorbell(dev);
            if (g_devs[dev].um_ready) {
                (void)gcl_ensure_um_ext_ring(dev);
                (void)gcl_ensure_peer_sem(dev);
            }
            if (g_devs[dev].um_ready && g_devs[dev].um_ext_cpu && g_peer_sem_va[dev]) {
                ew_flags |= GCL_RS_EV_IN_CAN_GPU_PEER_WAIT;
            }
        }
    }
    gcl_rs_event_wait_in ew_in = { Flags, ev->dev, dev, ew_flags };
    uint32_t ew_act = gcl_cuda_rs_event_wait_plan(&ew_in);
    if (ew_act == GCL_RS_EV_WAIT_INVALID_HANDLE) return CUDA_ERROR_INVALID_HANDLE;
    if (ew_act == GCL_RS_EV_WAIT_NOOP) return CUDA_SUCCESS;
    if (ew_act == GCL_RS_EV_WAIT_CACHE_INV) {
        MemoryBarrier();
        ev->complete = 1;
        if (dev >= 0 && dev < g_ndevs && g_devs[dev].um_ready && g_devs[dev].um.sem_va) {
            volatile uint32_t *cust = (volatile uint32_t *)(uintptr_t)(g_devs[dev].um.sem_va + 0x100);
            InterlockedOr((volatile LONG *)&cust[4], 2);
        }
        return CUDA_SUCCESS;
    }
    if (ew_act == GCL_RS_EV_WAIT_GPU_PEER_SEM) {
        gcl_drv_dev *cdc = &g_devs[dev];
        CRITICAL_SECTION *cs = cdc->dev_cs_init ? &cdc->dev_cs : (g_cs_init ? &g_um_cs : NULL);
        if (cs) EnterCriticalSection(cs);
        CUresult frc = flush_dev_batch(dev);
        int emitted = 0;
        if (frc == CUDA_SUCCESS) {
            uint64_t pva = g_peer_sem_va[dev] + (uint64_t)ev->dev * 64ULL;
            emitted = gcl_um_emit_peer_sem_locked(dev, pva, ev->peer_sem_seq, 0x00001003U, 1);
        }
        if (cs) LeaveCriticalSection(cs);
        if (frc != CUDA_SUCCESS) return frc;
        if (emitted) return CUDA_SUCCESS;
    }
    return cuEventSynchronize(hEvent);
}
DLLEXPORT CUresult cuStreamAttachMemAsync(CUstream hStream, CUdeviceptr dptr, size_t length, unsigned int flags) {
    (void)hStream; (void)dptr; (void)length; (void)flags;
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuCtxResetPersistingL2Cache(void) { return CUDA_SUCCESS; }
DLLEXPORT CUresult cuStreamGetFlags(CUstream hStream, unsigned int *flags) {
    gcl_rs_stream_info si;
    if (flags) *flags = (gcl_cuda_rs_stream_get_info((uint64_t)(uintptr_t)hStream, &si) == CUDA_SUCCESS) ? si.flags : 0U;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamGetPriority(CUstream hStream, int *priority) {
    gcl_rs_stream_info si;
    if (priority) *priority = (gcl_cuda_rs_stream_get_info((uint64_t)(uintptr_t)hStream, &si) == CUDA_SUCCESS) ? si.priority : 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamGetCtx(CUstream hStream, CUcontext *pctx) {
    gcl_rs_stream_info si;
    if (gcl_cuda_rs_stream_get_info((uint64_t)(uintptr_t)hStream, &si) == CUDA_SUCCESS) {
        int d = si.dev;
        if (pctx && d >= 0 && d < g_ndevs) {
            void *ec = get_et_primary_ctx(d);
            *pctx = ec ? (CUcontext)ec : (CUcontext)&g_devs[d].ctx_marker;
            return CUDA_SUCCESS;
        }
    }
    return cuCtxGetCurrent(pctx);
}
DLLEXPORT CUresult cuStreamGetCtx_v2(CUstream hStream, CUcontext *pctx, void **pgctx) {
    if (pgctx) *pgctx = NULL;
    return cuStreamGetCtx(hStream, pctx);
}
DLLEXPORT CUresult cuStreamGetId(CUstream hStream, unsigned long long *streamId) {
    const unsigned long long *slot = NULL;
    int dev = gcl_stream_dev(hStream);
    if (!streamId) return CUDA_ERROR_INVALID_VALUE;
    CUresult rc = gcl_resolve_id_slot(dev, hStream, 0, &slot);
    if (rc != CUDA_SUCCESS) return rc;
    *streamId = *slot;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamGetAttribute(CUstream hStream, int attr, void *value_out) {
    if (!value_out || !g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    uint64_t sh = (uint64_t)(uintptr_t)hStream;
    if (gcl_cuda_rs_stream_is_valid(sh)) {
        size_t cap = (attr == 1) ? 32U : ((attr == 3) ? 4U : 16U);
        return (CUresult)gcl_cuda_rs_stream_get_attr(sh, attr, (uint8_t *)value_out, cap);
    }
    gcl_drv_dev *dc = &g_devs[g_cur_dev];
    if (attr == 1 /* CU_STREAM_ATTRIBUTE_ACCESS_POLICY_WINDOW */) {
        memcpy(value_out, dc->stream_attr_apw, 32);
    } else if (attr == 3 /* CU_STREAM_ATTRIBUTE_SYNCHRONIZATION_POLICY */) {
        *(int *)value_out = dc->stream_sync_policy;
    } else {
        memset(value_out, 0, 16);
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamSetAttribute(CUstream hStream, int attr, const void *value) {
    if (!value || !g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    uint64_t sh = (uint64_t)(uintptr_t)hStream;
    if (gcl_cuda_rs_stream_is_valid(sh)) {
        size_t len = (attr == 1) ? 32U : ((attr == 3) ? 4U : 16U);
        CUresult r = (CUresult)gcl_cuda_rs_stream_set_attr(sh, attr, (const uint8_t *)value, len);
        if (r == CUDA_SUCCESS && attr == 1 && qpc_prof_on()) {
            size_t nb = 0; float hr = 0.0f;
            memcpy(&nb, (const uint8_t *)value + 8, sizeof(size_t));
            memcpy(&hr, (const uint8_t *)value + 16, sizeof(float));
            InterlockedIncrement64(&g_qp_apw_cnt);
            if ((LONG64)nb > g_qp_apw_max) g_qp_apw_max = (LONG64)nb;
            g_qp_apw_hr_milli = (LONG64)(hr * 1000.0f);
        }
        return r;
    }
    gcl_drv_dev *dc = &g_devs[g_cur_dev];
    if (attr == 1 /* CU_STREAM_ATTRIBUTE_ACCESS_POLICY_WINDOW */) {
        memcpy(dc->stream_attr_apw, value, 32);
        if (qpc_prof_on()) {
            size_t nb = 0; float hr = 0.0f;
            memcpy(&nb, (const uint8_t *)value + 8, sizeof(size_t));
            memcpy(&hr, (const uint8_t *)value + 16, sizeof(float));
            InterlockedIncrement64(&g_qp_apw_cnt);
            if ((LONG64)nb > g_qp_apw_max) g_qp_apw_max = (LONG64)nb;
            g_qp_apw_hr_milli = (LONG64)(hr * 1000.0f);
        }
    } else if (attr == 3 /* CU_STREAM_ATTRIBUTE_SYNCHRONIZATION_POLICY */) {
        dc->stream_sync_policy = *(const int *)value;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamCopyAttributes(CUstream dst, CUstream src) {
    return (CUresult)gcl_cuda_rs_stream_copy_attrs((uint64_t)(uintptr_t)dst, (uint64_t)(uintptr_t)src);
}
DLLEXPORT CUresult cuMemPoolSetAccess(CUmemoryPool pool, const void *map, size_t count) {
    int owner = pool_owner(pool);
    if (owner < 0 || !map || !count || count > (size_t)g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    uint64_t seen = 0;
    for (size_t i = 0; i < count; ++i) {
        int d[3];
        memcpy(d, (const char *)map + i*sizeof(d), sizeof(d));
        if (d[0] != 1 || d[1] < 0 || d[1] >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
        uint64_t bit = 1ULL << d[1];
        if (d[2] == 1) return CUDA_ERROR_NOT_SUPPORTED; /* read-only pools */
        if ((seen & bit) || (d[2] != 0 && d[2] != 3)) return CUDA_ERROR_INVALID_VALUE;
        seen |= bit;
        /* Copies via host UVA do not grant remote kernel access. */
        if (owner == d[1] && !d[2]) return CUDA_ERROR_INVALID_DEVICE;
        if (owner != d[1] && d[2]) return 217; /* CUDA_ERROR_PEER_ACCESS_UNSUPPORTED */
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemPoolGetAccess(int *flags, CUmemoryPool pool, void *location) {
    int owner = pool_owner(pool), loc[2];
    if (!flags || !location || owner < 0) return CUDA_ERROR_INVALID_VALUE;
    memcpy(loc, location, sizeof(loc));
    if (loc[0] != 1 || loc[1] < 0 || loc[1] >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    *flags = loc[1] == owner ? 3 : 0;
    return CUDA_SUCCESS;
}
typedef struct {
    uint32_t st_name;
    uint8_t  st_info;
    uint8_t  st_other;
    uint16_t st_shndx;
    uint64_t st_value;
    uint64_t st_size;
} Elf64_Sym;

/* CUDA Graphics Interop (D3D11 + OpenGL) backed by Rust SpinLock<GraphicsResourceTable>
 * and real VRAM-backed CUdeviceptr / CUarray allocations. */
DLLEXPORT CUresult cuArray3DCreate_v2(void **pHandle, const void *pAllocateArray);
DLLEXPORT CUresult cuArrayDestroy(void *hArray);
typedef struct { unsigned int num_levels; void *levels[16]; } gcl_mip_array_t;

typedef struct {
    uint64_t    res_handle;
    int         owner_dev;
    CUdeviceptr owned_dptr;
    void       *owned_array;
    void       *owned_mip_array;
    int         used;
} gcl_gfx_backing_entry;
static gcl_gfx_backing_entry g_gfx_backing[512];

static int gcl_is_valid_gl_image_target(unsigned target) {
    switch (target) {
    case 0x0DE1U: /* GL_TEXTURE_2D */
    case 0x806FU: /* GL_TEXTURE_3D */
    case 0x84F5U: /* GL_TEXTURE_RECTANGLE */
    case 0x8513U: /* GL_TEXTURE_CUBE_MAP */
    case 0x8515U: /* GL_TEXTURE_CUBE_MAP_POSITIVE_X */
    case 0x8516U: /* GL_TEXTURE_CUBE_MAP_NEGATIVE_X */
    case 0x8517U: /* GL_TEXTURE_CUBE_MAP_POSITIVE_Y */
    case 0x8518U: /* GL_TEXTURE_CUBE_MAP_NEGATIVE_Y */
    case 0x8519U: /* GL_TEXTURE_CUBE_MAP_POSITIVE_Z */
    case 0x851AU: /* GL_TEXTURE_CUBE_MAP_NEGATIVE_Z */
    case 0x8C1AU: /* GL_TEXTURE_2D_ARRAY */
    case 0x8D41U: /* GL_RENDERBUFFER */
    case 0x9009U: /* GL_TEXTURE_CUBE_MAP_ARRAY */
    case 0x9100U: /* GL_TEXTURE_2D_MULTISAMPLE */
    case 0x9102U: /* GL_TEXTURE_2D_MULTISAMPLE_ARRAY */
        return 1;
    default:
        return 0;
    }
}

static void gcl_gfx_record_backing(uint64_t h, int dev, CUdeviceptr dptr, void *arr, void *mip) {
    ensure_cs();
    EnterCriticalSection(&g_cs);
    for (int i = 0; i < 512; i++) {
        if (!g_gfx_backing[i].used) {
            g_gfx_backing[i].res_handle = h;
            g_gfx_backing[i].owner_dev = dev;
            g_gfx_backing[i].owned_dptr = dptr;
            g_gfx_backing[i].owned_array = arr;
            g_gfx_backing[i].owned_mip_array = mip;
            g_gfx_backing[i].used = 1;
            break;
        }
    }
    LeaveCriticalSection(&g_cs);
}

static void gcl_gfx_release_backing(uint64_t h) {
    ensure_cs();
    CUdeviceptr dptr = 0ULL;
    void *arr = NULL;
    void *mip = NULL;
    int dev = -1, found = 0;
    EnterCriticalSection(&g_cs);
    for (int i = 0; i < 512; i++) {
        if (g_gfx_backing[i].used && g_gfx_backing[i].res_handle == h) {
            dptr = g_gfx_backing[i].owned_dptr;
            arr = g_gfx_backing[i].owned_array;
            mip = g_gfx_backing[i].owned_mip_array;
            dev = g_gfx_backing[i].owner_dev;
            g_gfx_backing[i].used = 0;
            found = 1;
            break;
        }
    }
    LeaveCriticalSection(&g_cs);
    if (!found) return;
    if (mip) free(mip); /* level[0] == arr is destroyed right below */
    int saved_dev = g_cur_dev;
    if (dev >= 0 && dev < g_ndevs) g_cur_dev = dev;
    if (arr) (void)cuArrayDestroy(arr);
    if (dptr) (void)cuMemFree_v2(dptr);
    g_cur_dev = saved_dev;
}

DLLEXPORT CUresult cuGLInit(void) {
    if (!g_inited) {
        CUresult ir = cuInit(0);
        if (ir != CUDA_SUCCESS) return ir;
    }
    return (g_ndevs > 0) ? CUDA_SUCCESS : CUDA_ERROR_NO_DEVICE;
}

DLLEXPORT CUresult cuGLGetDevices_v2(unsigned *count, CUdevice *dev, unsigned max, int list) {
    if (!count) return CUDA_ERROR_INVALID_VALUE;
    if (list < 1 || list > 3) return CUDA_ERROR_INVALID_VALUE;
    if (!g_inited) {
        CUresult ir = cuInit(0);
        if (ir != CUDA_SUCCESS) {
            *count = 0;
            return ir;
        }
    }
    if (g_ndevs <= 0) {
        *count = 0;
        return CUDA_ERROR_NO_DEVICE;
    }
    unsigned total = (unsigned)g_ndevs;
    unsigned n = (dev && max < total) ? max : total;
    if (dev) {
        for (unsigned i = 0; i < n; i++) dev[i] = (CUdevice)i;
    }
    *count = dev ? n : total;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuD3D11GetDevice(CUdevice *dev, void *adapter) {
    if (!dev || !adapter) return CUDA_ERROR_INVALID_VALUE;
    if (g_ndevs <= 0) return CUDA_ERROR_NO_DEVICE;
    *dev = 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuD3D11GetDevices(unsigned *count, CUdevice *dev, unsigned max, void *d3d, int list) {
    if (!count || !d3d) return CUDA_ERROR_INVALID_VALUE;
    if (list < 1 || list > 3) return CUDA_ERROR_INVALID_VALUE;
    if (g_ndevs <= 0) {
        *count = 0;
        return CUDA_ERROR_NO_DEVICE;
    }
    unsigned total = (unsigned)g_ndevs;
    unsigned n = (dev && max < total) ? max : total;
    if (dev) {
        for (unsigned i = 0; i < n; i++) dev[i] = (CUdevice)i;
    }
    *count = dev ? n : total;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphicsD3D11RegisterResource(void **res, void *resource, unsigned flags) {
    if (!res || !resource) return CUDA_ERROR_INVALID_VALUE;
    if ((flags & ~0x0FU) != 0U || (flags & 0x03U) == 0x03U) return CUDA_ERROR_INVALID_VALUE;
    if (g_ndevs <= 0) return CUDA_ERROR_NO_DEVICE;
    uint64_t h = 0;
    CUresult rc = (CUresult)gcl_cuda_rs_gfx_register(
        g_cur_dev, 1U, (uint64_t)(uintptr_t)resource, 0ULL, 0, 0ULL, (uint32_t)flags, &h);
    if (rc != CUDA_SUCCESS) return rc;
    *res = (void *)(uintptr_t)h;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphicsGLRegisterBuffer(void **res, unsigned buffer, unsigned flags) {
    if (!res || buffer == 0U) return CUDA_ERROR_INVALID_VALUE;
    if ((flags & ~0x0FU) != 0U || (flags & 0x03U) == 0x03U) return CUDA_ERROR_INVALID_VALUE;
    if (!g_inited) {
        CUresult ir = cuInit(0);
        if (ir != CUDA_SUCCESS) return ir;
    }
    if (g_ndevs <= 0) return CUDA_ERROR_NO_DEVICE;
    /* Allocate real VRAM backing (64 MiB covers 4K RGBA32/RGBA16F PBOs/VBOs; fall back if tight). */
    static const size_t try_sizes[3] = { 64ULL << 20, 32ULL << 20, 4ULL << 20 };
    CUdeviceptr backing_dptr = 0ULL;
    size_t backing_sz = 0;
    CUresult ar = CUDA_ERROR_OUT_OF_MEMORY;
    for (int k = 0; k < 3; k++) {
        ar = cuMemAlloc_v2(&backing_dptr, try_sizes[k]);
        if (ar == CUDA_SUCCESS && backing_dptr != 0ULL) {
            backing_sz = try_sizes[k];
            break;
        }
    }
    if (ar != CUDA_SUCCESS || backing_dptr == 0ULL) return ar;
    uint64_t h = 0;
    CUresult rc = (CUresult)gcl_cuda_rs_gfx_register(
        g_cur_dev, 2U, (uint64_t)buffer, (uint64_t)backing_dptr, backing_sz, 0ULL, (uint32_t)flags, &h);
    if (rc != CUDA_SUCCESS) {
        (void)cuMemFree_v2(backing_dptr);
        return rc;
    }
    gcl_gfx_record_backing(h, g_cur_dev, backing_dptr, NULL, NULL);
    *res = (void *)(uintptr_t)h;
    return CUDA_SUCCESS;
}
static void gcl_gl_map_internal_format(int ifmt, int *out_fmt, unsigned int *out_chans) {
    /* CUarray_format:
     * 0x01 = UNSIGNED_INT8,  0x02 = UNSIGNED_INT16, 0x03 = UNSIGNED_INT32,
     * 0x08 = SIGNED_INT8,    0x09 = SIGNED_INT16,   0x0A = SIGNED_INT32,
     * 0x10 = HALF (fp16),    0x20 = FLOAT (fp32). */
    switch ((unsigned int)ifmt) {
    /* ---- 8-bit unsigned normalized / uint8 ---- */
    case 4U:      /* legacy 4-component base internalFormat */
    case 3U:      /* legacy 3-component base internalFormat */
    case 0x1908U: /* GL_RGBA */
    case 0x1907U: /* GL_RGB */
    case 0x8058U: /* GL_RGBA8 */
    case 0x8051U: /* GL_RGB8 */
    case 0x8C43U: /* GL_SRGB8_ALPHA8 */
    case 0x8C42U: /* GL_SRGB_ALPHA */
    case 0x8C41U: /* GL_SRGB8 */
    case 0x8C40U: /* GL_SRGB */
    case 0x80E1U: /* GL_BGRA */
    case 0x80E0U: /* GL_BGR */
    case 0x8D7CU: /* GL_RGBA8UI */
    case 0x8D7DU: /* GL_RGB8UI */
        *out_fmt = 0x01; *out_chans = 4U; return;
    case 2U:      /* legacy 2-component */
    case 0x822BU: /* GL_RG8 */
    case 0x8227U: /* GL_RG */
    case 0x8238U: /* GL_RG8UI */
    case 0x190AU: /* GL_LUMINANCE_ALPHA */
    case 0x8045U: /* GL_LUMINANCE8_ALPHA8 */
        *out_fmt = 0x01; *out_chans = 2U; return;
    case 1U:      /* legacy 1-component */
    case 0x8229U: /* GL_R8 */
    case 0x1903U: /* GL_RED */
    case 0x8232U: /* GL_R8UI */
    case 0x1909U: /* GL_LUMINANCE */
    case 0x8040U: /* GL_LUMINANCE8 */
    case 0x1906U: /* GL_ALPHA */
    case 0x803CU: /* GL_ALPHA8 */
    case 0x8049U: /* GL_INTENSITY */
    case 0x804BU: /* GL_INTENSITY8 */
        *out_fmt = 0x01; *out_chans = 1U; return;

    /* ---- 8-bit signed / snorm ---- */
    case 0x8D8EU: /* GL_RGBA8I */
    case 0x8D8FU: /* GL_RGB8I */
    case 0x8F97U: /* GL_RGBA8_SNORM */
    case 0x8F96U: /* GL_RGB8_SNORM */
        *out_fmt = 0x08; *out_chans = 4U; return;
    case 0x8237U: /* GL_RG8I */
    case 0x8F95U: /* GL_RG8_SNORM */
        *out_fmt = 0x08; *out_chans = 2U; return;
    case 0x8231U: /* GL_R8I */
    case 0x8F94U: /* GL_R8_SNORM */
        *out_fmt = 0x08; *out_chans = 1U; return;

    /* ---- 16-bit unsigned normalized / uint16 / packed 10-bit ---- */
    case 0x805BU: /* GL_RGBA16 */
    case 0x805AU: /* GL_RGBA12 */
    case 0x8054U: /* GL_RGB16 */
    case 0x8052U: /* GL_RGB10 */
    case 0x8059U: /* GL_RGB10_A2 */
    case 0x906FU: /* GL_RGB10_A2UI */
    case 0x8D76U: /* GL_RGBA16UI */
    case 0x8D77U: /* GL_RGB16UI */
        *out_fmt = 0x02; *out_chans = 4U; return;
    case 0x822CU: /* GL_RG16 */
    case 0x823AU: /* GL_RG16UI */
    case 0x8048U: /* GL_LUMINANCE16_ALPHA16 */
        *out_fmt = 0x02; *out_chans = 2U; return;
    case 0x822AU: /* GL_R16 */
    case 0x8234U: /* GL_R16UI */
    case 0x8042U: /* GL_LUMINANCE16 */
    case 0x803EU: /* GL_ALPHA16 */
    case 0x804DU: /* GL_INTENSITY16 */
    case 0x81A5U: /* GL_DEPTH_COMPONENT16 */
        *out_fmt = 0x02; *out_chans = 1U; return;

    /* ---- 16-bit signed / snorm ---- */
    case 0x8D88U: /* GL_RGBA16I */
    case 0x8D89U: /* GL_RGB16I */
    case 0x8F9BU: /* GL_RGBA16_SNORM */
    case 0x8F9AU: /* GL_RGB16_SNORM */
        *out_fmt = 0x09; *out_chans = 4U; return;
    case 0x8239U: /* GL_RG16I */
    case 0x8F99U: /* GL_RG16_SNORM */
        *out_fmt = 0x09; *out_chans = 2U; return;
    case 0x8233U: /* GL_R16I */
    case 0x8F98U: /* GL_R16_SNORM */
        *out_fmt = 0x09; *out_chans = 1U; return;

    /* ---- 32-bit unsigned int ---- */
    case 0x8D70U: /* GL_RGBA32UI */
    case 0x8D71U: /* GL_RGB32UI */
        *out_fmt = 0x03; *out_chans = 4U; return;
    case 0x823CU: /* GL_RG32UI */
        *out_fmt = 0x03; *out_chans = 2U; return;
    case 0x8236U: /* GL_R32UI */
    case 0x88F0U: /* GL_DEPTH24_STENCIL8 */
    case 0x81A6U: /* GL_DEPTH_COMPONENT24 */
        *out_fmt = 0x03; *out_chans = 1U; return;

    /* ---- 32-bit signed int ---- */
    case 0x8D82U: /* GL_RGBA32I */
    case 0x8D83U: /* GL_RGB32I */
        *out_fmt = 0x0A; *out_chans = 4U; return;
    case 0x823BU: /* GL_RG32I */
        *out_fmt = 0x0A; *out_chans = 2U; return;
    case 0x8235U: /* GL_R32I */
        *out_fmt = 0x0A; *out_chans = 1U; return;

    /* ---- 16-bit half float ---- */
    case 0x881AU: /* GL_RGBA16F */
    case 0x881BU: /* GL_RGB16F */
        *out_fmt = 0x10; *out_chans = 4U; return;
    case 0x822FU: /* GL_RG16F */
        *out_fmt = 0x10; *out_chans = 2U; return;
    case 0x822DU: /* GL_R16F */
        *out_fmt = 0x10; *out_chans = 1U; return;

    /* ---- 32-bit float ---- */
    case 0x8814U: /* GL_RGBA32F */
    case 0x8815U: /* GL_RGB32F */
        *out_fmt = 0x20; *out_chans = 4U; return;
    case 0x8230U: /* GL_RG32F */
        *out_fmt = 0x20; *out_chans = 2U; return;
    case 0x822EU: /* GL_R32F */
    case 0x8CACU: /* GL_DEPTH_COMPONENT32F */
    case 0x1902U: /* GL_DEPTH_COMPONENT */
        *out_fmt = 0x20; *out_chans = 1U; return;

    default:
        *out_fmt = 0x01; /* Default to UNSIGNED_INT8 RGBA when GL texture is present */
        *out_chans = 4U;
        return;
    }
}

static int gcl_gl_probe_image_desc(unsigned image, unsigned target,
                                   size_t *out_w, size_t *out_h, size_t *out_d,
                                   int *out_fmt, unsigned int *out_chans) {
    typedef void *(WINAPI *pfn_wglGetCurrentContext)(void);
    typedef PROC  (WINAPI *pfn_wglGetProcAddress)(LPCSTR);
    typedef void  (WINAPI *pfn_glGetIntegerv)(unsigned int, int *);
    typedef void  (WINAPI *pfn_glBindTexture)(unsigned int, unsigned int);
    typedef void  (WINAPI *pfn_glGetTexLevelParameteriv)(unsigned int, int, unsigned int, int *);
    typedef unsigned int (WINAPI *pfn_glGetError)(void);
    typedef void  (WINAPI *pfn_glBindRenderbuffer)(unsigned int, unsigned int);
    typedef void  (WINAPI *pfn_glGetRenderbufferParameteriv)(unsigned int, unsigned int, int *);

    HMODULE hgl = GetModuleHandleA("opengl32.dll");
    if (!hgl) return 0;

    pfn_wglGetCurrentContext p_wglGetCurrentContext =
        (pfn_wglGetCurrentContext)(void *)GetProcAddress(hgl, "wglGetCurrentContext");
    if (!p_wglGetCurrentContext || p_wglGetCurrentContext() == NULL) return 0;

    pfn_wglGetProcAddress p_wglGetProcAddress =
        (pfn_wglGetProcAddress)(void *)GetProcAddress(hgl, "wglGetProcAddress");
    pfn_glGetIntegerv p_glGetIntegerv =
        (pfn_glGetIntegerv)(void *)GetProcAddress(hgl, "glGetIntegerv");
    pfn_glGetError p_glGetError =
        (pfn_glGetError)(void *)GetProcAddress(hgl, "glGetError");
    if (!p_glGetIntegerv || !p_glGetError) return 0;

    int w = 0, h = 0, d = 0, ifmt = 0;
    __try {
        for (int ei = 0; ei < 8 && p_glGetError() != 0U; ei++) {}

        if (target == 0x8D41U /* GL_RENDERBUFFER */) {
            pfn_glBindRenderbuffer p_glBindRenderbuffer = p_wglGetProcAddress
                ? (pfn_glBindRenderbuffer)(void *)p_wglGetProcAddress("glBindRenderbuffer") : NULL;
            pfn_glGetRenderbufferParameteriv p_glGetRenderbufferParameteriv = p_wglGetProcAddress
                ? (pfn_glGetRenderbufferParameteriv)(void *)p_wglGetProcAddress("glGetRenderbufferParameteriv") : NULL;
            if (!p_glBindRenderbuffer || !p_glGetRenderbufferParameteriv) return 0;
            int prev_rb = 0;
            p_glGetIntegerv(0x8CA7U /* GL_RENDERBUFFER_BINDING */, &prev_rb);
            p_glBindRenderbuffer(0x8D41U, image);
            p_glGetRenderbufferParameteriv(0x8D41U, 0x8D42U /* GL_RENDERBUFFER_WIDTH */, &w);
            p_glGetRenderbufferParameteriv(0x8D41U, 0x8D43U /* GL_RENDERBUFFER_HEIGHT */, &h);
            p_glGetRenderbufferParameteriv(0x8D41U, 0x8D44U /* GL_RENDERBUFFER_INTERNAL_FORMAT */, &ifmt);
            p_glBindRenderbuffer(0x8D41U, (unsigned int)prev_rb);
            for (int ei = 0; ei < 8 && p_glGetError() != 0U; ei++) {}
        } else {
            pfn_glBindTexture p_glBindTexture =
                (pfn_glBindTexture)(void *)GetProcAddress(hgl, "glBindTexture");
            pfn_glGetTexLevelParameteriv p_glGetTexLevelParameteriv =
                (pfn_glGetTexLevelParameteriv)(void *)GetProcAddress(hgl, "glGetTexLevelParameteriv");
            if (!p_glBindTexture || !p_glGetTexLevelParameteriv) return 0;

            unsigned int bind_target = target;
            unsigned int binding_pname = 0x8069U; /* GL_TEXTURE_BINDING_2D */
            unsigned int query_target = target;
            if (target == 0x0DE1U) {
                binding_pname = 0x8069U; /* GL_TEXTURE_BINDING_2D */
            } else if (target == 0x84F5U) {
                binding_pname = 0x84F6U; /* GL_TEXTURE_BINDING_RECTANGLE */
            } else if (target == 0x806FU) {
                binding_pname = 0x806AU; /* GL_TEXTURE_BINDING_3D */
            } else if (target == 0x8513U) {
                binding_pname = 0x8514U; /* GL_TEXTURE_BINDING_CUBE_MAP */
                query_target = 0x8515U;  /* GL_TEXTURE_CUBE_MAP_POSITIVE_X */
            } else if (target >= 0x8515U && target <= 0x851AU) {
                bind_target = 0x8513U;   /* GL_TEXTURE_CUBE_MAP */
                binding_pname = 0x8514U; /* GL_TEXTURE_BINDING_CUBE_MAP */
                query_target = target;
            } else if (target == 0x8C1AU) {
                binding_pname = 0x8C1DU; /* GL_TEXTURE_BINDING_2D_ARRAY */
            } else if (target == 0x9009U) {
                binding_pname = 0x900AU; /* GL_TEXTURE_BINDING_CUBE_MAP_ARRAY */
            } else if (target == 0x9100U) {
                binding_pname = 0x9104U; /* GL_TEXTURE_BINDING_2D_MULTISAMPLE */
            } else if (target == 0x9102U) {
                binding_pname = 0x9105U; /* GL_TEXTURE_BINDING_2D_MULTISAMPLE_ARRAY */
            } else {
                return 0;
            }

            int prev_tex = 0;
            p_glGetIntegerv(binding_pname, &prev_tex);
            p_glBindTexture(bind_target, image);
            p_glGetTexLevelParameteriv(query_target, 0, 0x1000U /* GL_TEXTURE_WIDTH */, &w);
            p_glGetTexLevelParameteriv(query_target, 0, 0x1001U /* GL_TEXTURE_HEIGHT */, &h);
            if (target == 0x806FU || target == 0x8C1AU || target == 0x9009U || target == 0x9102U) {
                p_glGetTexLevelParameteriv(query_target, 0, 0x8071U /* GL_TEXTURE_DEPTH */, &d);
            }
            p_glGetTexLevelParameteriv(query_target, 0, 0x1003U /* GL_TEXTURE_INTERNAL_FORMAT */, &ifmt);
            p_glBindTexture(bind_target, (unsigned int)prev_tex);
            for (int ei = 0; ei < 8 && p_glGetError() != 0U; ei++) {}
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return 0;
    }

    if (w <= 0 || h <= 0) return 0;
    int fmt = 0x01;
    unsigned int chans = 4U;
    gcl_gl_map_internal_format(ifmt, &fmt, &chans);
    *out_w = (size_t)w;
    *out_h = (size_t)h;
    *out_d = (target == 0x8513U) ? 6U : ((d > 0) ? (size_t)d : 1U);
    *out_fmt = fmt;
    *out_chans = chans;
    return 1;
}

DLLEXPORT CUresult cuGraphicsGLRegisterImage(void **res, unsigned image, unsigned target, unsigned flags) {
    if (!res || image == 0U || !gcl_is_valid_gl_image_target(target)) return CUDA_ERROR_INVALID_VALUE;
    if ((flags & ~0x0FU) != 0U || (flags & 0x03U) == 0x03U) return CUDA_ERROR_INVALID_VALUE;
    if (!g_inited) {
        CUresult ir = cuInit(0);
        if (ir != CUDA_SUCCESS) return ir;
    }
    if (g_ndevs <= 0) return CUDA_ERROR_NO_DEVICE;
    /* Probe live OpenGL texture/renderbuffer level-0 dimensions & internalFormat when a WGL context
     * is current so cuArrayGetDescriptor_v2 / cuArray3DGetDescriptor_v2 match DVIP's exact data type
     * (e.g. GL_RGBA8 -> CU_AD_FORMAT_UNSIGNED_INT8=0x01, GL_RGBA16F -> HALF=0x10, GL_RGBA32F -> FLOAT=0x20),
     * falling back cleanly to 4K tiers when no OpenGL context is active. */
    unsigned int arr_flags = 0U;
    if (flags & 0x04U /* CU_GRAPHICS_REGISTER_FLAGS_SURFACE_LDST */) arr_flags |= 0x02U; /* CUDA_ARRAY3D_SURFACE_LDST */
    if (flags & 0x08U /* CU_GRAPHICS_REGISTER_FLAGS_TEXTURE_GATHER */) arr_flags |= 0x08U; /* CUDA_ARRAY3D_TEXTURE_GATHER */
    size_t depth = 1U;
    if (target == 0x8513U /* GL_TEXTURE_CUBE_MAP */) {
        depth = 6U;
        arr_flags |= 0x04U; /* CUDA_ARRAY3D_CUBEMAP */
    } else if (target == 0x8C1AU || target == 0x9009U || target == 0x9102U) {
        arr_flags |= 0x01U; /* CUDA_ARRAY3D_LAYERED */
    } else if (target == 0x806FU /* GL_TEXTURE_3D */) {
        depth = 16U;
    }
    typedef struct { size_t Width, Height, Depth; int Format; unsigned int NumChannels, Flags; } gcl_gl_arr3d_desc;
    gcl_gl_arr3d_desc tries[5];
    int ntries = 0;
    size_t gl_w = 0, gl_h = 0, gl_d = 0;
    int gl_fmt = 0;
    unsigned int gl_chans = 0;
    if (gcl_gl_probe_image_desc(image, target, &gl_w, &gl_h, &gl_d, &gl_fmt, &gl_chans)) {
        tries[ntries] = (gcl_gl_arr3d_desc){ gl_w, gl_h, (gl_d > 0U) ? gl_d : depth, gl_fmt, gl_chans, arr_flags };
        ntries++;
    }
    tries[ntries++] = (gcl_gl_arr3d_desc){
        (target == 0x806FU) ? 256U : 4096U, (target == 0x806FU) ? 256U : 2160U, depth, 0x20 /* FLOAT */, 4U, arr_flags
    };
    tries[ntries++] = (gcl_gl_arr3d_desc){
        (target == 0x806FU) ? 128U : 3840U, (target == 0x806FU) ? 128U : 2160U, depth, 0x10 /* HALF */,  4U, arr_flags
    };
    tries[ntries++] = (gcl_gl_arr3d_desc){
        (target == 0x806FU) ?  64U : 1920U, (target == 0x806FU) ?  64U : 1080U, depth, 0x10 /* HALF */,  4U, arr_flags
    };
    tries[ntries++] = (gcl_gl_arr3d_desc){
        256U, 256U, (depth > 6U ? 4U : depth), 0x01 /* UINT8 */, 4U, arr_flags
    };
    void *backing_arr = NULL;
    CUresult ar = CUDA_ERROR_OUT_OF_MEMORY;
    for (int k = 0; k < ntries; k++) {
        ar = cuArray3DCreate_v2(&backing_arr, &tries[k]);
        if (ar == CUDA_SUCCESS && backing_arr != NULL) break;
    }
    if (ar != CUDA_SUCCESS || !backing_arr) return ar;
    gcl_mip_array_t *mip = (gcl_mip_array_t *)calloc(1, sizeof(*mip));
    if (!mip) {
        (void)cuArrayDestroy(backing_arr);
        return CUDA_ERROR_OUT_OF_MEMORY;
    }
    mip->num_levels = 1U;
    mip->levels[0] = backing_arr;
    uint64_t h = 0;
    uint64_t host_h = ((uint64_t)target << 32) | (uint64_t)image;
    CUresult rc = (CUresult)gcl_cuda_rs_gfx_register(
        g_cur_dev, 3U, host_h, 0ULL, 0, (uint64_t)(uintptr_t)backing_arr, (uint32_t)flags, &h);
    if (rc != CUDA_SUCCESS) {
        free(mip);
        (void)cuArrayDestroy(backing_arr);
        return rc;
    }
    gcl_gfx_record_backing(h, g_cur_dev, 0ULL, backing_arr, mip);
    *res = (void *)(uintptr_t)h;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphicsResourceSetMapFlags_v2(void *res, unsigned flags) {
    return (CUresult)gcl_cuda_rs_gfx_set_map_flags((uint64_t)(uintptr_t)res, (uint32_t)flags);
}
DLLEXPORT CUresult cuGraphicsMapResources(unsigned n, void **res, CUstream stream) {
    (void)stream;
    if (n > 0U && !res) return CUDA_ERROR_INVALID_VALUE;
    return (CUresult)gcl_cuda_rs_gfx_map_resources((const uint64_t *)(const void *)res, (uint32_t)n);
}
DLLEXPORT CUresult cuGraphicsUnmapResources(unsigned n, void **res, CUstream stream) {
    (void)stream;
    if (n > 0U && !res) return CUDA_ERROR_INVALID_VALUE;
    return (CUresult)gcl_cuda_rs_gfx_unmap_resources((const uint64_t *)(const void *)res, (uint32_t)n);
}
DLLEXPORT CUresult cuGraphicsUnregisterResource(void *res) {
    uint64_t rh = (uint64_t)(uintptr_t)res;
    CUresult rc = (CUresult)gcl_cuda_rs_gfx_unregister(rh);
    if (rc == CUDA_SUCCESS) {
        gcl_gfx_release_backing(rh);
    }
    return rc;
}
DLLEXPORT CUresult cuGraphicsResourceGetMappedPointer_v2(CUdeviceptr *ptr, size_t *size, void *res) {
    return (CUresult)gcl_cuda_rs_gfx_get_mapped_pointer((uint64_t)(uintptr_t)res, (uint64_t *)ptr, size);
}
DLLEXPORT CUresult cuGraphicsSubResourceGetMappedArray(void **array, void *res, unsigned index, unsigned mip) {
    if (!array) return CUDA_ERROR_INVALID_VALUE;
    uint64_t arr = 0;
    CUresult rc = (CUresult)gcl_cuda_rs_gfx_get_subresource_mapped_array(
        (uint64_t)(uintptr_t)res, (uint32_t)index, (uint32_t)mip, &arr);
    if (rc != CUDA_SUCCESS) return rc;
    *array = (void *)(uintptr_t)arr;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphicsResourceGetMappedMipmappedArray(void **pMipmappedArray, void *res) {
    if (!pMipmappedArray) return CUDA_ERROR_INVALID_VALUE;
    uint64_t rh = (uint64_t)(uintptr_t)res;
    uint64_t arr = 0;
    CUresult rc = (CUresult)gcl_cuda_rs_gfx_get_subresource_mapped_array(rh, 0U, 0U, &arr);
    if (rc != CUDA_SUCCESS) return rc;
    ensure_cs();
    void *mip = NULL;
    EnterCriticalSection(&g_cs);
    for (int i = 0; i < 512; i++) {
        if (g_gfx_backing[i].used && g_gfx_backing[i].res_handle == rh) {
            mip = g_gfx_backing[i].owned_mip_array;
            break;
        }
    }
    LeaveCriticalSection(&g_cs);
    if (!mip) return (CUresult)212 /* CUDA_ERROR_NOT_MAPPED_AS_ARRAY */;
    *pMipmappedArray = mip;
    return CUDA_SUCCESS;
}
/* CUDA 1.x exports use 32-bit outputs, even on win64. Never truncate VA. */
DLLEXPORT CUresult cuModuleGetGlobal(uint32_t *dptr, uint32_t *bytes, CUmodule mod, const char *name) {
    CUdeviceptr va = 0;
    size_t sz = 0;
    CUresult rc = cuModuleGetGlobal_v2(&va, &sz, mod, name);
    if (rc != CUDA_SUCCESS) return rc;
    if ((dptr && va > UINT32_MAX) || (bytes && sz > UINT32_MAX))
        return CUDA_ERROR_NOT_SUPPORTED;
    if (dptr) *dptr = (uint32_t)va;
    if (bytes) *bytes = (uint32_t)sz;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuModuleGetGlobal_v2(CUdeviceptr *dptr, size_t *bytes, CUmodule hmod, const char *name) {
    if (!hmod || !name) return CUDA_ERROR_INVALID_VALUE;
    uint64_t hm = (uint64_t)(uintptr_t)hmod;
    gcl_rs_mod_info mi;
    CUresult mrc = (CUresult)gcl_cuda_rs_mod_get_info(hm, &mi);
    if (mrc != CUDA_SUCCESS) return mrc;
    if (!mi.cubin_ptr && mi.comp_buf_ptr) {
        mod_ensure_cubin(hmod);
        if (gcl_cuda_rs_mod_get_info(hm, &mi) != CUDA_SUCCESS) return CUDA_ERROR_INVALID_HANDLE;
    }
    if (!mi.cubin_ptr || mi.cubin_len < sizeof(Elf64_Ehdr)) return CUDA_ERROR_NOT_FOUND;

    if (!mi.sym_checked) {
        uint64_t sbloom[2] = { 0ULL, 0ULL };
        uint32_t sc = gcl_cuda_rs_elf64_populate_sym_bloom((const uint8_t *)(uintptr_t)mi.cubin_ptr, mi.cubin_len, sbloom);
        uint32_t hsyms = sc ? 1U : 0U;
        (void)gcl_cuda_rs_mod_set_sym_bloom(hm, sbloom, hsyms);
        mi.sym_checked = 1U;
        mi.has_syms = hsyms;
        mi.sym_bloom[0] = sbloom[0];
        mi.sym_bloom[1] = sbloom[1];
    }
    if (!mi.has_syms || !gcl_bloom_may_have(mi.sym_bloom, fnv1a64(name))) {
        if (dptr) *dptr = 0;
        if (bytes) *bytes = 0;
        return CUDA_ERROR_NOT_FOUND;
    }

    size_t nlen = strlen(name);
    {
        uint64_t cva = 0ULL;
        size_t csz = 0U;
        if (gcl_cuda_rs_glob_cache_lookup(hm, g_cur_dev, (const uint8_t *)name, nlen, &cva, &csz)) {
            if (dptr) *dptr = (CUdeviceptr)cva;
            if (bytes) *bytes = csz;
            return CUDA_SUCCESS;
        }
    }

    gcl_rs_elf64_sym sym = {0};
    if (gcl_cuda_rs_elf64_find_symbol((const uint8_t *)(uintptr_t)mi.cubin_ptr, mi.cubin_len, (const uint8_t *)name, nlen, &sym)) {
        /* A constant symbol aliases the context's QMD CB3 storage.
           The module owns that allocation, never the global cache. */
        int32_t cb3_kind = gcl_cuda_rs_validate_const3_sym(&sym, mi.cubin_len);
        if (cb3_kind < 0) return CUDA_ERROR_INVALID_VALUE;
        if (cb3_kind > 0) {
            int dev = g_cur_dev;
            if (dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
            mod_ensure_cb3(hmod, dev);
            gcl_rs_mod_dev_const dc_mod;
            if (gcl_cuda_rs_mod_get_dev_const(hm, dev, &dc_mod) != CUDA_SUCCESS || !dc_mod.cb3_va) {
                return CUDA_ERROR_OUT_OF_MEMORY;
            }
            if (dptr) *dptr = dc_mod.cb3_va + sym.st_value;
            if (bytes) *bytes = (size_t)sym.st_size;
            return CUDA_SUCCESS;
        }
        size_t sz = (size_t)(sym.st_size ? sym.st_size : 16);
        CUdeviceptr va = 0;
        CUresult r = cuMemAlloc_v2(&va, sz);
        if (r != CUDA_SUCCESS) return r;
        {
            size_t ioff = 0U, ilen = 0U;
            if (gcl_cuda_rs_global_init_copy_range(&sym, mi.cubin_len, &ioff, &ilen)) {
                const uint8_t *init = (const uint8_t *)(uintptr_t)mi.cubin_ptr + ioff;
                cuMemcpyHtoD_v2(va, init, ilen);
            }
        }
        (void)gcl_cuda_rs_glob_cache_insert(hm, g_cur_dev, (const uint8_t *)name, nlen, (uint64_t)va, sz);
        if (dptr) *dptr = va;
        if (bytes) *bytes = sz;
        NLOG("[nvcuda] cuModuleGetGlobal(%s) -> va=0x%llx sz=%zu\n",
             name, (unsigned long long)va, sz);
        if (strstr(name, "deviceConstants")) g_after_glob = 1;
        return CUDA_SUCCESS;
    }
    NLOG("[nvcuda] cuModuleGetGlobal(%s) NOT_FOUND\n", name);
    if (dptr) *dptr = 0;
    if (bytes) *bytes = 0;
    return CUDA_ERROR_NOT_FOUND;
}
DLLEXPORT CUresult cuFuncGetName(const char **name, CUfunction hfunc) {
    if (!name || !hfunc) return CUDA_ERROR_INVALID_VALUE;
    const uint8_t *nm = NULL;
    CUresult r = (CUresult)gcl_cuda_rs_mod_func_get_name((uint64_t)(uintptr_t)hfunc, &nm);
    if (r != CUDA_SUCCESS) return r;
    *name = (const char *)nm;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuKernelGetName(const char **name, CUfunction hfunc) {
    return cuFuncGetName(name, hfunc);
}
DLLEXPORT CUresult cuPointerGetAttributes(unsigned int numAttributes, int *attributes, void **data, CUdeviceptr ptr) {
    if (!attributes || !data) return CUDA_ERROR_INVALID_VALUE;
    for (unsigned int i = 0; i < numAttributes; i++) {
        cuPointerGetAttribute(data[i], attributes[i], ptr);
    }
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuStreamCreateWithPriority(CUstream *phStream, unsigned int flags, int priority) {
    if (!phStream) return CUDA_ERROR_INVALID_VALUE;
    gcl_rs_stream_info si;
    memset(&si, 0, sizeof(si));
    CUresult rc = (CUresult)gcl_cuda_rs_stream_create(g_cur_dev, flags, priority, &si);
    if (rc != CUDA_SUCCESS) return rc;
    if (si.slot_idx < 1024U) g_stream_id_slots[si.slot_idx] = (unsigned long long)si.stream_id;
    *phStream = (CUstream)(uintptr_t)si.handle;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamGetDevice(CUstream hStream, CUdevice *device) {
    gcl_rs_stream_info si;
    if (device && gcl_cuda_rs_stream_get_info((uint64_t)(uintptr_t)hStream, &si) == CUDA_SUCCESS) {
        *device = si.dev;
        return CUDA_SUCCESS;
    }
    return cuCtxGetDevice(device);
}
DLLEXPORT CUresult cuEventRecordWithFlags(CUevent hEvent, CUstream hStream, unsigned int flags) {
    CUresult vrc = (CUresult)gcl_cuda_rs_ctx_event_validate_record_flags(flags);
    if (vrc != CUDA_SUCCESS) return vrc;
    return cuEventRecord_impl(hEvent, hStream, flags);
}
DLLEXPORT CUresult cuThreadExchangeStreamCaptureMode(int *mode) {
    if (mode) *mode = 0; /* CU_STREAM_CAPTURE_MODE_GLOBAL */
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamGetCaptureInfo(CUstream hStream, int *captureStatus, unsigned long long *id) {
    (void)hStream;
    if (captureStatus) *captureStatus = gcl_is_capturing(hStream);
    if (id) *id = gcl_is_capturing(hStream) ? g_capture_id : 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamGetCaptureInfo_v2(CUstream hStream, int *captureStatus, unsigned long long *id, CUgraph *graph, const CUgraphNode **deps, size_t *numDeps) {
    (void)hStream;
    if (captureStatus) *captureStatus = gcl_is_capturing(hStream);
    if (id) *id = gcl_is_capturing(hStream) ? g_capture_id : 0;
    if (graph) *graph = gcl_is_capturing(hStream) ? g_cap_graph : NULL;
    if (deps) *deps = NULL;
    if (numDeps) *numDeps = 0;
    watch_va_init();
    if (g_watch_va) { fprintf(stderr, "[WVA API] cuStreamGetCaptureInfo_v2 cap=%d\n", g_capturing); fflush(stderr); }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuOccupancyAvailableDynamicSMemPerBlock(size_t *dynamicSmemSize, CUfunction func, int numBlocks, int blockSize) {
    (void)func; (void)numBlocks; (void)blockSize;
    if (dynamicSmemSize) *dynamicSmemSize = 49152;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuLibraryGetGlobal(CUdeviceptr *dptr, size_t *bytes, CUmodule lib, const char *name) {
    return cuModuleGetGlobal_v2(dptr, bytes, lib, name);
}
DLLEXPORT CUresult cuLaunchKernelEx(const void *config, CUfunction f, void **kernelParams, void **extra) {
    if (!config) return CUDA_ERROR_INVALID_VALUE;
    const struct {
        unsigned int gridDimX, gridDimY, gridDimZ;
        unsigned int blockDimX, blockDimY, blockDimZ;
        unsigned int sharedMemBytes;
        CUstream hStream;
        const void *attrs;
        unsigned int numAttrs;
    } *c = config;
    if (c->numAttrs > 0U) {
        uint32_t cx = 0U, cy = 0U, cz = 0U, np = 0U;
        CUresult arc = (CUresult)gcl_cuda_rs_parse_launch_attrs(c->attrs, c->numAttrs, &cx, &cy, &cz, &np);
        if (arc != CUDA_SUCCESS) return arc;
        int dev = (g_cur_dev >= 0 && g_cur_dev < g_ndevs) ? g_cur_dev : 0;
        gcl_rs_launch_dims ldims = {
            c->gridDimX, c->gridDimY, c->gridDimZ,
            c->blockDimX, c->blockDimY, c->blockDimZ,
            c->sharedMemBytes, 0U, cx, cy, cz,
            g_devs[dev].cc_major, g_devs[dev].cc_minor,
            (g_devs[dev].max_smem_per_sm > 0) ? (uint32_t)g_devs[dev].max_smem_per_sm : 0U,
            np, 0U
        };
        CUresult vrc = (CUresult)gcl_cuda_rs_validate_launch_dims(&ldims);
        if (vrc != CUDA_SUCCESS) return vrc;
    }
    return cuLaunchKernel(f, c->gridDimX, c->gridDimY, c->gridDimZ,
                          c->blockDimX, c->blockDimY, c->blockDimZ,
                          c->sharedMemBytes, c->hStream, kernelParams, extra);
}

DLLEXPORT CUresult cuOccupancyMaxActiveBlocksPerMultiprocessor(int *numBlocks, CUfunction func, int blockSize, size_t dynamicSMemSize) {
    if (!numBlocks || blockSize <= 0) return CUDA_ERROR_INVALID_VALUE;
    int dev = g_cur_dev;
    int max_thr = 1536, max_blk = 16, max_smem = 102400;
    uint32_t regs = 32, static_smem = 0;
    if (func) {
        gcl_rs_func_info fi;
        if (gcl_cuda_rs_mod_func_get_info((uint64_t)(uintptr_t)func, &fi) == CUDA_SUCCESS) {
            dev = fi.dev;
            if (fi.regs > 0) regs = fi.regs;
            static_smem = fi.shmem;
        }
    }
    if (dev >= 0 && dev < g_ndevs) {
        if (g_devs[dev].max_threads_per_sm > 0) max_thr = g_devs[dev].max_threads_per_sm;
        if (g_devs[dev].max_blocks_per_sm > 0)  max_blk = g_devs[dev].max_blocks_per_sm;
        if (g_devs[dev].max_smem_per_sm > 0)    max_smem = g_devs[dev].max_smem_per_sm;
    }
    *numBlocks = gcl_cuda_rs_calc_occupancy_blocks(max_thr, max_blk, max_smem, regs, static_smem, blockSize, (uint64_t)dynamicSMemSize);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuOccupancyMaxActiveBlocksPerMultiprocessorWithFlags(int *numBlocks, CUfunction func, int blockSize, size_t dynamicSMemSize, unsigned int flags) {
    (void)flags;
    return cuOccupancyMaxActiveBlocksPerMultiprocessor(numBlocks, func, blockSize, dynamicSMemSize);
}
typedef size_t (*gcl_occ_b2d_fn)(int);
DLLEXPORT CUresult cuOccupancyMaxPotentialBlockSizeWithFlags(int *minGridSize, int *blockSize, CUfunction func, gcl_occ_b2d_fn blockSizeToDynamicSMemSize, size_t dynamicSMemSize, int blockSizeLimit, unsigned int flags) {
    (void)flags;
    if (!blockSize) return CUDA_ERROR_INVALID_VALUE;
    int lim = (blockSizeLimit > 0 && blockSizeLimit <= 1024) ? blockSizeLimit : 1024;
    int best_bs = 256, best_warps = 0, best_blks = 1;
    for (int bs = 32; bs <= lim; bs += 32) {
        size_t dsm = blockSizeToDynamicSMemSize ? blockSizeToDynamicSMemSize(bs) : dynamicSMemSize;
        int blks = 0;
        if (cuOccupancyMaxActiveBlocksPerMultiprocessor(&blks, func, bs, dsm) == CUDA_SUCCESS && blks > 0) {
            int warps = blks * (bs / 32);
            if (warps > best_warps || (warps == best_warps && bs > best_bs)) {
                best_warps = warps;
                best_bs = bs;
                best_blks = blks;
            }
        }
    }
    *blockSize = best_bs;
    if (minGridSize) {
        int sms = (g_cur_dev >= 0 && g_cur_dev < g_ndevs && g_devs[g_cur_dev].sm_count > 0) ? g_devs[g_cur_dev].sm_count : 1;
        *minGridSize = best_blks * sms;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuOccupancyMaxPotentialBlockSize(int *minGridSize, int *blockSize, CUfunction func, gcl_occ_b2d_fn blockSizeToDynamicSMemSize, size_t dynamicSMemSize, int blockSizeLimit) {
    return cuOccupancyMaxPotentialBlockSizeWithFlags(minGridSize, blockSize, func, blockSizeToDynamicSMemSize, dynamicSMemSize, blockSizeLimit, 0);
}
DLLEXPORT CUresult cuOccupancyMaxPotentialClusterSize(int *clusterSize, CUfunction func, const void *config) {
    (void)func; (void)config;
    if (!clusterSize) return CUDA_ERROR_INVALID_VALUE;
    int cc_maj = (g_cur_dev >= 0 && g_cur_dev < g_ndevs) ? g_devs[g_cur_dev].cc_major : 8;
    *clusterSize = (cc_maj >= 9) ? 8 : 1;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuOccupancyMaxActiveClusters(int *numClusters, CUfunction func, const void *config) {
    if (!numClusters) return CUDA_ERROR_INVALID_VALUE;
    const struct { unsigned int gx, gy, gz, bx, by, bz, smem; } *c = config;
    int bs = c ? (int)((c->bx ? c->bx : 1U) * (c->by ? c->by : 1U) * (c->bz ? c->bz : 1U)) : 256;
    size_t smem = c ? (size_t)c->smem : 0;
    int blks = 1;
    cuOccupancyMaxActiveBlocksPerMultiprocessor(&blks, func, bs, smem);
    int sms = (g_cur_dev >= 0 && g_cur_dev < g_ndevs && g_devs[g_cur_dev].sm_count > 0) ? g_devs[g_cur_dev].sm_count : 1;
    *numClusters = (blks > 0 ? blks : 1) * sms;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemHostGetFlags(unsigned int *pFlags, void *p) {
    if (!pFlags || !p) return CUDA_ERROR_INVALID_VALUE;
    ensure_cs();
    EnterCriticalSection(&g_cs);
    for (int i = 0; i < GCL_MAX_HOST_PINS; i++) {
        const gcl_host_pin_entry *e = &g_host_pins[i];
        if (e->used && e->host && (uintptr_t)p >= (uintptr_t)e->host &&
            (uintptr_t)p - (uintptr_t)e->host < e->req_len) {
            *pFlags = e->flags;
            LeaveCriticalSection(&g_cs);
            return CUDA_SUCCESS;
        }
    }
    for (int i = 0; i < GCL_MAX_UVA_PINS; i++) {
        const gcl_uva_pin *e = &g_uva[i];
        if (e->used && e->host && (uintptr_t)p >= (uintptr_t)e->host &&
            (uintptr_t)p - (uintptr_t)e->host < e->len) {
            *pFlags = e->flags;
            LeaveCriticalSection(&g_cs);
            return CUDA_SUCCESS;
        }
    }
    LeaveCriticalSection(&g_cs);
    return CUDA_ERROR_INVALID_VALUE;
}
DLLEXPORT CUresult cuCtxDetach(CUcontext ctx) { (void)ctx; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuLaunchCooperativeKernel(CUfunction f, unsigned int gx, unsigned int gy, unsigned int gz,
                                             unsigned int bx, unsigned int by, unsigned int bz,
                                             unsigned int shmem, CUstream st, void **params) {
    return cuLaunchKernel(f, gx, gy, gz, bx, by, bz, shmem, st, params, NULL);
}
DLLEXPORT CUresult cuMemAllocPitch(CUdeviceptr *dptr, size_t *pPitch, size_t WidthInBytes, size_t Height, unsigned int ElementSizeBytes) {
    (void)ElementSizeBytes;
    size_t pitch = (WidthInBytes + 511ULL) & ~511ULL;
    if (pPitch) *pPitch = pitch;
    return cuMemAlloc_v2(dptr, pitch * Height);
}
DLLEXPORT CUresult cuDeviceGetTexture1DLinearMaxWidth(size_t *maxWidth, int format, int numChannels, CUdevice dev) {
    (void)format; (void)numChannels; (void)dev;
    if (maxWidth) *maxWidth = 134217728ULL;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuFlushGPUDirectRDMAWrites(int target, int scope) {
    (void)target; (void)scope;
    return CUDA_SUCCESS;
}

typedef struct {
    uint8_t *buf;
    size_t sz;
    gcl_rs_jit_options jit;
} gcl_link_state;

DLLEXPORT CUresult cuLinkCreate_v2(unsigned int numOptions, void *options, void **optionValues, void **stateOut) {
    if (!stateOut) return CUDA_ERROR_INVALID_VALUE;
    gcl_rs_jit_options jopt;
    CUresult jrc = (CUresult)gcl_cuda_rs_jit_parse_options(numOptions, (const uint32_t *)options, (const uint64_t *)(const void *)optionValues, &jopt);
    if (jrc != CUDA_SUCCESS) return jrc;
    gcl_link_state *ls = (gcl_link_state *)calloc(1, sizeof(*ls));
    if (!ls) return CUDA_ERROR_OUT_OF_MEMORY;
    ls->jit = jopt;
    if (jopt.info_log_buf && jopt.info_log_size) ((char *)(uintptr_t)jopt.info_log_buf)[0] = '\0';
    if (jopt.error_log_buf && jopt.error_log_size) ((char *)(uintptr_t)jopt.error_log_buf)[0] = '\0';
    *stateOut = ls;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuLinkCreate(unsigned int numOptions, void *options, void **optionValues, void **stateOut) {
    return cuLinkCreate_v2(numOptions, options, optionValues, stateOut);
}
DLLEXPORT CUresult cuLinkAddData_v2(void *state, int type, void *data, size_t size, const char *name, unsigned int numOptions, void *options, void **optionValues) {
    (void)type; (void)name;
    if (numOptions > 0) {
        gcl_rs_jit_options jopt;
        CUresult jrc = (CUresult)gcl_cuda_rs_jit_parse_options(numOptions, (const uint32_t *)options, (const uint64_t *)(const void *)optionValues, &jopt);
        if (jrc != CUDA_SUCCESS) return jrc;
    }
    gcl_link_state *ls = (gcl_link_state *)state;
    if (!ls || !data || !size) return CUDA_SUCCESS;
    /* Keep the largest/latest cubin ELF (0x7f ELF) or raw payload */
    if (!ls->buf || gcl_cuda_rs_container_classify((const uint8_t *)data, size) == 1U) {
        uint8_t *cp = (uint8_t *)malloc(size);
        if (!cp) return CUDA_ERROR_OUT_OF_MEMORY;
        memcpy(cp, data, size);
        free(ls->buf);
        ls->buf = cp;
        ls->sz = size;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuLinkAddData(void *state, int type, void *data, size_t size, const char *name, unsigned int numOptions, void *options, void **optionValues) {
    return cuLinkAddData_v2(state, type, data, size, name, numOptions, options, optionValues);
}
DLLEXPORT CUresult cuLinkComplete(void *state, void **cubinOut, size_t *sizeOut) {
    gcl_link_state *ls = (gcl_link_state *)state;
    if (cubinOut) *cubinOut = ls ? ls->buf : NULL;
    if (sizeOut)  *sizeOut  = ls ? ls->sz  : 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuLinkDestroy(void *state) {
    gcl_link_state *ls = (gcl_link_state *)state;
    if (ls) { free(ls->buf); free(ls); }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuLinkAddFile_v2(void *state, int type, const char *path, unsigned int numOptions, void *options, void **optionValues) {
    if (!state || !path) return CUDA_ERROR_INVALID_VALUE;
    FILE *fp = fopen(path, "rb");
    if (!fp) return CUDA_ERROR_NOT_FOUND;
    fseek(fp, 0, SEEK_END);
    long sz = ftell(fp);
    fseek(fp, 0, SEEK_SET);
    if (sz <= 0) { fclose(fp); return CUDA_SUCCESS; }
    void *tmp = malloc((size_t)sz);
    if (!tmp) { fclose(fp); return CUDA_ERROR_OUT_OF_MEMORY; }
    size_t rd = fread(tmp, 1, (size_t)sz, fp);
    fclose(fp);
    CUresult r = cuLinkAddData_v2(state, type, tmp, rd, path, numOptions, options, optionValues);
    free(tmp);
    return r;
}
DLLEXPORT CUresult cuLinkAddFile(void *state, int type, const char *path, unsigned int numOptions, void *options, void **optionValues) {
    return cuLinkAddFile_v2(state, type, path, numOptions, options, optionValues);
}
DLLEXPORT CUresult cuKernelGetLibrary(CUmodule *pLib, CUfunction kernel) {
    if (!pLib || !kernel) return CUDA_ERROR_INVALID_VALUE;
    gcl_rs_func_info fi;
    CUresult r = (CUresult)gcl_cuda_rs_mod_func_get_info((uint64_t)(uintptr_t)kernel, &fi);
    if (r != CUDA_SUCCESS) return r;
    *pLib = (CUmodule)(uintptr_t)fi.mod_handle;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDevicePrimaryCtxRelease_v2(CUdevice dev) { return cuDevicePrimaryCtxRelease(dev); }
DLLEXPORT CUresult cuDevicePrimaryCtxReset_v2(CUdevice dev) { return cuDevicePrimaryCtxReset(dev); }
DLLEXPORT CUresult cuDevicePrimaryCtxSetFlags_v2(CUdevice dev, unsigned int flags) { return cuDevicePrimaryCtxSetFlags(dev, flags); }
DLLEXPORT CUresult cuCtxCreate_v4(CUcontext *pctx, void *ctxCreateParams, unsigned int flags, CUdevice dev) {
    (void)ctxCreateParams;
    return cuCtxCreate_v2(pctx, flags, dev);
}
static CUresult cuMemsetD16_impl(CUdeviceptr dstDevice, unsigned short us, size_t N, CUstream st, int is_async) {
    if (!N) return CUDA_SUCCESS;
    if (is_async && N <= (SIZE_MAX / 2U)) {
        size_t bytes = N * 2U;
        if (bytes >= 16 && (((uint64_t)dstDevice | bytes) & 15) == 0 && (bytes / 16ULL) <= 0xFFFFFFFFULL) {
            uint64_t off = 0;
            gcl_drv_buf *b = find_buf_cur_first(dstDevice, &off);
            if (b && !gcl_fill_is_concurrent(&g_devs[b->dev], st)) {
                uint32_t pat = (uint32_t)us | ((uint32_t)us << 16);
                CUresult ar = gcl_memset_gr_async(dstDevice, pat, bytes, is_async ? st : NULL);
                if (ar != CUDA_ERROR_NOT_READY) return ar;
            }
        }
    }
    CUresult prep = gcl_prepare_fill_st(dstDevice, N, 2, st, is_async);
    if (prep != CUDA_SUCCESS) return prep;
    size_t bytes = N * 2;
    size_t seedN = (N < 2048) ? N : 2048;
    size_t seedB = (seedN * 2) & ~(size_t)15;
    if (!seedB) {
        uint16_t *tmp = (uint16_t *)malloc(bytes);
        if (!tmp) return CUDA_ERROR_OUT_OF_MEMORY;
        for (size_t i = 0; i < N; i++) tmp[i] = us;
        CUresult r = cuMemcpyHtoD_v2(dstDevice, tmp, bytes);
        free(tmp); return r;
    }
    uint16_t *tmp = (uint16_t *)malloc(seedB);
    if (!tmp) return CUDA_ERROR_OUT_OF_MEMORY;
    for (size_t i = 0; i < seedB / 2; i++) tmp[i] = us;
    CUresult r = cuMemcpyHtoD_v2(dstDevice, tmp, seedB);
    free(tmp);
    if (r != CUDA_SUCCESS) return r;
    size_t filled = seedB;
    while (filled < bytes) {
        size_t step = ((bytes - filled) < filled) ? (bytes - filled) : filled;
        step &= ~(size_t)15;
        if (!step) {
            uint16_t tail[8];
            for (int k = 0; k < 8; k++) tail[k] = us;
            r = cuMemcpyHtoD_v2(dstDevice + filled, tail, bytes - filled);
            break;
        }
        r = cuMemcpyDtoD_v2(dstDevice + filled, dstDevice, step);
        if (r != CUDA_SUCCESS) return r;
        filled += step;
    }
    return r;
}
DLLEXPORT CUresult cuMemsetD16_v2(CUdeviceptr dstDevice, unsigned short us, size_t N) {
    return cuMemsetD16_impl(dstDevice, us, N, NULL, 0);
}
DLLEXPORT CUresult cuMemsetD16Async(CUdeviceptr d, unsigned short us, size_t N, CUstream st) {
    if (gcl_is_capturing(st)) { gcl_capture_push_aux32(7, (uint32_t)us, (uint64_t)d, 0, N, g_cur_dev, st); return CUDA_SUCCESS; }
    return cuMemsetD16_impl(d, us, N, st, 1);
}
static CUresult cuMemsetD32_impl(CUdeviceptr dstDevice, unsigned int ui, size_t N, CUstream st, int is_async) {
    if (!N) return CUDA_SUCCESS;
    if (is_async && N <= (SIZE_MAX / 4U)) {
        size_t bytes = N * 4U;
        if (bytes >= 16 && (((uint64_t)dstDevice | bytes) & 15) == 0 && (bytes / 16ULL) <= 0xFFFFFFFFULL) {
            uint64_t off = 0;
            gcl_drv_buf *b = find_buf_cur_first(dstDevice, &off);
            if (b && !gcl_fill_is_concurrent(&g_devs[b->dev], st)) {
                CUresult ar = gcl_memset_gr_async(dstDevice, (uint32_t)ui, bytes, is_async ? st : NULL);
                if (ar != CUDA_ERROR_NOT_READY) return ar;
            }
        }
    }
    CUresult prep = gcl_prepare_fill_st(dstDevice, N, 4, st, is_async);
    if (prep != CUDA_SUCCESS) return prep;
    size_t bytes = N * 4;
    size_t seedN = (N < 1024) ? N : 1024;
    size_t seedB = (seedN * 4) & ~(size_t)15;
    if (!seedB) {
        uint32_t *tmp = (uint32_t *)malloc(bytes);
        if (!tmp) return CUDA_ERROR_OUT_OF_MEMORY;
        for (size_t i = 0; i < N; i++) tmp[i] = ui;
        CUresult r = cuMemcpyHtoD_v2(dstDevice, tmp, bytes);
        free(tmp); return r;
    }
    uint32_t *tmp = (uint32_t *)malloc(seedB);
    if (!tmp) return CUDA_ERROR_OUT_OF_MEMORY;
    for (size_t i = 0; i < seedB / 4; i++) tmp[i] = ui;
    CUresult r = cuMemcpyHtoD_v2(dstDevice, tmp, seedB);
    free(tmp);
    if (r != CUDA_SUCCESS) return r;
    size_t filled = seedB;
    while (filled < bytes) {
        size_t step = ((bytes - filled) < filled) ? (bytes - filled) : filled;
        step &= ~(size_t)15;
        if (!step) {
            uint32_t tail[4] = { ui, ui, ui, ui };
            r = cuMemcpyHtoD_v2(dstDevice + filled, tail, bytes - filled);
            break;
        }
        r = cuMemcpyDtoD_v2(dstDevice + filled, dstDevice, step);
        if (r != CUDA_SUCCESS) return r;
        filled += step;
    }
    return r;
}
DLLEXPORT CUresult cuMemsetD32_v2(CUdeviceptr dstDevice, unsigned int ui, size_t N) {
    return cuMemsetD32_impl(dstDevice, ui, N, NULL, 0);
}
DLLEXPORT CUresult cuMemsetD32Async(CUdeviceptr d, unsigned int ui, size_t N, CUstream st) {
    if (gcl_is_capturing(st)) { gcl_capture_push_aux32(8, ui, (uint64_t)d, 0, N, g_cur_dev, st); return CUDA_SUCCESS; }
    return cuMemsetD32_impl(d, ui, N, st, 1);
}
typedef struct {
    int dev;
    void (*fn)(void *);
    void *userData;
    volatile LONG *pending;
} gcl_host_func_arg;
static DWORD WINAPI gcl_host_func_worker(LPVOID lp) {
    gcl_host_func_arg *a = (gcl_host_func_arg *)lp;
    CUresult sr = sync_dev_hw(a->dev);
    if (sr == CUDA_SUCCESS) {
        a->fn(a->userData);
    } else if (a->dev >= 0 && a->dev < g_ndevs && !g_devs[a->dev].sticky_err) {
        g_devs[a->dev].sticky_err = (int)sr;
    }
    InterlockedDecrement(a->pending);
    free(a);
    return 0;
}
DLLEXPORT CUresult cuLaunchHostFunc(CUstream hStream, void (*fn)(void *), void *userData) {
    if (!fn) return CUDA_ERROR_INVALID_VALUE;
    if (gcl_is_capturing(hStream)) {
        gcl_capture_push_aux(5, 0, (uint64_t)(uintptr_t)fn, (uint64_t)(uintptr_t)userData, 0, g_cur_dev, hStream);
        return CUDA_SUCCESS;
    }
    gcl_rs_stream_info si;
    int valid_s = (gcl_cuda_rs_stream_get_info((uint64_t)(uintptr_t)hStream, &si) == CUDA_SUCCESS);
    int dev = valid_s ? si.dev : g_cur_dev;
    if (dev >= 0 && dev < g_ndevs && g_devs[dev].sticky_err)
        return (CUresult)g_devs[dev].sticky_err;
    if (!valid_s) {
        flush_all_batches();
        CUresult sr = sync_dev_hw(dev);
        if (sr != CUDA_SUCCESS) return sr;
        fn(userData);
        return CUDA_SUCCESS;
    }
    volatile LONG *pend = &g_stream_hp_pool[si.hp_pool_idx & 255U];
    flush_all_batches();
    if (dev >= 0 && dev < g_ndevs && g_devs[dev].sticky_err)
        return (CUresult)g_devs[dev].sticky_err;
    gcl_host_func_arg *a = (gcl_host_func_arg *)malloc(sizeof(*a));
    if (a && pend) {
        a->dev = dev;
        a->fn = fn;
        a->userData = userData;
        a->pending = pend;
        InterlockedIncrement(pend);
        HANDLE th = CreateThread(NULL, 0, gcl_host_func_worker, a, 0, NULL);
        if (th) {
            CloseHandle(th);
            return CUDA_SUCCESS;
        }
        InterlockedDecrement(pend);
        free(a);
    }
    CUresult sr = sync_dev_hw(dev);
    if (sr != CUDA_SUCCESS) return sr;
    fn(userData);
    return CUDA_SUCCESS;
}
static int check_wait_cond32(uint32_t cur, uint32_t val, unsigned int flags) {
    return gcl_cuda_rs_check_wait_cond32(cur, val, flags);
}
/* Stream memory operations use the stream's address space even when a
 * different context is current. Do not resolve identical VAs on a peer. */
static CUresult gcl_stream_flag_lookup(CUstream stream, CUdeviceptr addr, size_t width,
                                       int *dev, void **hp) {
    *dev = gcl_stream_dev(stream);
    *hp = NULL;
    if (*dev < 0 || *dev >= g_ndevs || !addr || (addr & (width - 1)))
        return CUDA_ERROR_INVALID_VALUE;
    for (int pass = 0; pass < 2 && !*hp; ++pass) {
        for (int i = 0; i < GCL_MAX_UVA_PINS; ++i) {
            const gcl_uva_pin *pin = &g_uva[i];
            if (!pin->used || pin->dev != *dev) continue;
            uint64_t base = pass ? (uintptr_t)pin->host : pin->gpu_va;
            if (addr < base || addr - base >= pin->len) continue;
            size_t off = (size_t)(addr - base);
            if (width > pin->len - off) return CUDA_ERROR_INVALID_VALUE;
            *hp = (uint8_t *)pin->host + off;
            break;
        }
    }
    if (!*hp) {
        uint64_t off = 0;
        gcl_drv_buf *b = find_buf_dev(addr, *dev, &off);
        if (!b || off >= b->len || width > b->len - off) return CUDA_ERROR_INVALID_VALUE;
    }
    return CUDA_SUCCESS;
}
static CUresult gcl_stream_flag_target(CUstream stream, CUdeviceptr addr, size_t width,
                                       int *dev, void **hp) {
    CUresult rc = gcl_stream_flag_lookup(stream,addr,width,dev,hp);
    if (rc) return rc;
    rc = flush_dev_batch(*dev);
    return rc == CUDA_SUCCESS ? sync_dev_hw(*dev) : rc;
}
static CUresult gcl_stream_flag_copy(int dev, CUdeviceptr addr, void *val, size_t width, int write) {
    int saved = g_cur_dev;
    g_cur_dev = dev;
    CUresult rc = write ? cuMemcpyHtoD_v2(addr, val, width) : cuMemcpyDtoH_v2(val, addr, width);
    g_cur_dev = saved;
    return rc;
}
static CUresult gcl_batch_mem(CUstream stream, unsigned count, const void *params, unsigned flags, int v2);
static CUresult gcl_capture_flag(CUstream stream, unsigned op, CUdeviceptr addr, uint64_t value, unsigned flags) {
    uint64_t params[6] = {op,addr,value,flags,0,0};
    return gcl_batch_mem(stream,1,params,0,1);
}

typedef struct {
    void *hp;
    uint32_t value;
    unsigned int flags;
    volatile LONG *pending;
} gcl_wait_val32_arg;
static DWORD WINAPI gcl_wait_val32_worker(LPVOID lp) {
    gcl_wait_val32_arg *a = (gcl_wait_val32_arg *)lp;
    ULONGLONG t0 = GetTickCount64();
    for (;;) {
        uint32_t cur = *(volatile uint32_t *)a->hp;
        if (check_wait_cond32(cur, a->value, a->flags)) break;
        if (GetTickCount64() - t0 > 65000ULL) break;
        Sleep(1);
    }
    InterlockedDecrement(a->pending);
    free(a);
    return 0;
}
typedef struct {
    int dev;
    void *hp;
    uint32_t value;
    volatile LONG *wait_pending;
    volatile LONG *write_pending;
} gcl_write_val32_arg;
static DWORD WINAPI gcl_write_val32_worker(LPVOID lp) {
    gcl_write_val32_arg *a = (gcl_write_val32_arg *)lp;
    if (a->wait_pending) gcl_wait_host_pending(a->wait_pending);
    CUresult sr = sync_dev_hw(a->dev);
    if (sr == CUDA_SUCCESS) {
        *(volatile uint32_t *)a->hp = a->value;
        _mm_sfence();
    } else if (a->dev >= 0 && a->dev < g_ndevs) {
        g_devs[a->dev].sticky_err = (int)sr;
    }
    InterlockedDecrement(a->write_pending);
    free(a);
    return 0;
}
DLLEXPORT CUresult cuStreamWaitValue32(CUstream stream, CUdeviceptr addr, unsigned int value, unsigned int flags) {
    if (flags & ~0x40000003U) return CUDA_ERROR_INVALID_VALUE;
    if (flags & 0x40000000U) return CUDA_ERROR_NOT_SUPPORTED;
    if (gcl_is_capturing(stream)) return gcl_capture_flag(stream,1,addr,value,flags);
    int dev;
    void *hp;
    CUresult r = gcl_stream_flag_target(stream, addr, 4, &dev, &hp);
    if (r != CUDA_SUCCESS) return r;
    if (hp) {
        gcl_rs_stream_info si;
        if (gcl_cuda_rs_stream_get_info((uint64_t)(uintptr_t)stream, &si) == CUDA_SUCCESS) {
            volatile LONG *hp_ptr = &g_stream_hp_pool[si.hp_pool_idx & 255U];
            if (check_wait_cond32(*(volatile uint32_t *)hp, value, flags)) return CUDA_SUCCESS;
            gcl_wait_val32_arg *a = (gcl_wait_val32_arg *)malloc(sizeof(*a));
            if (a) {
                a->hp = hp;
                a->value = value;
                a->flags = flags;
                a->pending = hp_ptr;
                InterlockedIncrement(hp_ptr);
                HANDLE th = CreateThread(NULL, 0, gcl_wait_val32_worker, a, 0, NULL);
                if (th) {
                    CloseHandle(th);
                    return CUDA_SUCCESS;
                }
                InterlockedDecrement(hp_ptr);
                free(a);
            }
        }
    }
    ULONGLONG t0 = GetTickCount64();
    for (;;) {
        uint32_t cur = 0;
        if (hp) {
            cur = *(volatile uint32_t *)hp;
        } else {
            CUresult dr = gcl_stream_flag_copy(dev, addr, &cur, 4, 0);
            if (dr != CUDA_SUCCESS) return dr;
        }
        if (check_wait_cond32(cur, value, flags)) return CUDA_SUCCESS;
        if (GetTickCount64() - t0 > 30000ULL) return CUDA_ERROR_NOT_READY;
        for (int s = 0; s < 32; s++) _mm_pause();
        SwitchToThread();
    }
}
DLLEXPORT CUresult cuStreamWaitValue32_v2(CUstream stream, CUdeviceptr addr, unsigned int value, unsigned int flags) {
    return cuStreamWaitValue32(stream, addr, value, flags);
}
DLLEXPORT CUresult cuStreamWriteValue32(CUstream stream, CUdeviceptr addr, unsigned int value, unsigned int flags) {
    if (flags > 1) return CUDA_ERROR_INVALID_VALUE;
    if (gcl_is_capturing(stream)) return gcl_capture_flag(stream,2,addr,value,flags);
    (void)flags;
    if (!addr) return CUDA_ERROR_INVALID_VALUE;
    if (wf_on()) {
        fprintf(stderr, "[WF-WR32] st=%p addr=%llx val=%u\n", (void *)stream, (unsigned long long)addr, value);
        fflush(stderr);
    }
    int dev;
    void *hp;
    CUresult r = gcl_stream_flag_target(stream, addr, 4, &dev, &hp);
    if (r != CUDA_SUCCESS) return r;
    if (dev >= 0 && dev < g_ndevs && g_devs[dev].sticky_err) return (CUresult)g_devs[dev].sticky_err;
    if (hp) {
        gcl_rs_stream_info si;
        if (gcl_cuda_rs_stream_get_info((uint64_t)(uintptr_t)stream, &si) == CUDA_SUCCESS) {
            volatile LONG *hp_ptr = &g_stream_hp_pool[si.hp_pool_idx & 255U];
            volatile LONG *wr_ptr = &g_stream_wr_pool[si.wr_pool_idx & 255U];
            int has_hp = (InterlockedCompareExchange(hp_ptr, 0, 0) > 0);
            int has_gpu = (dev >= 0 && dev < g_ndevs && (g_devs[dev].hw_pending || g_devs[dev].nbatch > 0));
            if (has_hp || has_gpu) {
                if (dev >= 0 && dev < g_ndevs && g_devs[dev].nbatch > 0) {
                    CUresult fr = flush_dev_batch(dev);
                    if (fr != CUDA_SUCCESS) {
                        if (g_devs[dev].sticky_err) return (CUresult)g_devs[dev].sticky_err;
                        return fr;
                    }
                }
                gcl_write_val32_arg *a = (gcl_write_val32_arg *)malloc(sizeof(*a));
                if (a) {
                    a->dev = dev;
                    a->hp = hp;
                    a->value = value;
                    a->wait_pending = has_hp ? hp_ptr : NULL;
                    a->write_pending = wr_ptr;
                    InterlockedIncrement(wr_ptr);
                    HANDLE th = CreateThread(NULL, 0, gcl_write_val32_worker, a, 0, NULL);
                    if (th) {
                        CloseHandle(th);
                        return CUDA_SUCCESS;
                    }
                    InterlockedDecrement(wr_ptr);
                    free(a);
                }
            }
        }
        *(volatile uint32_t *)hp = value;
        _mm_sfence();
        return CUDA_SUCCESS;
    }
    return gcl_stream_flag_copy(dev, addr, &value, 4, 1);
}
DLLEXPORT CUresult cuStreamWriteValue32_v2(CUstream stream, CUdeviceptr addr, unsigned int value, unsigned int flags) {
    return cuStreamWriteValue32(stream, addr, value, flags);
}
DLLEXPORT CUresult cuStreamBatchMemOp(CUstream stream, unsigned int count, void *paramArray, unsigned int flags);
static int check_wait_cond64(uint64_t cur, uint64_t val, unsigned int flags) {
    switch (flags & 0xFU) {
        case 0: return ((int64_t)(cur - val) >= 0); /* GEQ */
        case 1: return (cur == val);                /* EQ */
        case 2: return ((cur & val) != 0);          /* AND */
        case 3: return (~(cur | val) != 0);         /* NOR */
        default: return (cur == val);
    }
}
DLLEXPORT CUresult cuStreamWaitValue64(CUstream stream, CUdeviceptr addr, uint64_t value, unsigned int flags) {
    if (flags & ~0x40000003U) return CUDA_ERROR_INVALID_VALUE;
    if (flags & 0x40000000U) return CUDA_ERROR_NOT_SUPPORTED;
    if (gcl_is_capturing(stream)) return gcl_capture_flag(stream,4,addr,value,flags);
    int dev;
    void *hp;
    CUresult r = gcl_stream_flag_target(stream, addr, 8, &dev, &hp);
    if (r != CUDA_SUCCESS) return r;
    ULONGLONG t0 = GetTickCount64();
    for (;;) {
        uint64_t cur = 0;
        if (hp) {
            cur = *(volatile uint64_t *)hp;
        } else {
            CUresult dr = gcl_stream_flag_copy(dev, addr, &cur, 8, 0);
            if (dr != CUDA_SUCCESS) return dr;
        }
        if (check_wait_cond64(cur, value, flags)) return CUDA_SUCCESS;
        if (GetTickCount64() - t0 > 30000ULL) return CUDA_ERROR_NOT_READY;
        for (int s = 0; s < 32; s++) _mm_pause();
        SwitchToThread();
    }
}
DLLEXPORT CUresult cuStreamWaitValue64_v2(CUstream stream, CUdeviceptr addr, uint64_t value, unsigned int flags) {
    return cuStreamWaitValue64(stream, addr, value, flags);
}
DLLEXPORT CUresult cuStreamWriteValue64(CUstream stream, CUdeviceptr addr, uint64_t value, unsigned int flags) {
    if (flags > 1) return CUDA_ERROR_INVALID_VALUE;
    if (gcl_is_capturing(stream)) return gcl_capture_flag(stream,5,addr,value,flags);
    (void)flags;
    if (!addr) return CUDA_ERROR_INVALID_VALUE;
    int dev;
    void *hp;
    CUresult r = gcl_stream_flag_target(stream, addr, 8, &dev, &hp);
    if (r != CUDA_SUCCESS) return r;
    if (hp) {
        *(volatile uint64_t *)hp = value;
        _mm_sfence();
        return CUDA_SUCCESS;
    }
    return gcl_stream_flag_copy(dev, addr, &value, 8, 1);
}
DLLEXPORT CUresult cuStreamWriteValue64_v2(CUstream stream, CUdeviceptr addr, uint64_t value, unsigned int flags) {
    return cuStreamWriteValue64(stream, addr, value, flags);
}
typedef void (*CUstreamCallback)(CUstream hStream, CUresult status, void *userData);
DLLEXPORT CUresult cuStreamAddCallback(CUstream hStream, CUstreamCallback callback, void *userData, unsigned int flags) {
    (void)flags;
    if (!callback) return CUDA_ERROR_INVALID_VALUE;
    if (gcl_is_capturing(hStream)) {
        gcl_capture_push_aux(5, 1, (uint64_t)(uintptr_t)callback, (uint64_t)(uintptr_t)userData, 0, g_cur_dev, hStream);
        return CUDA_SUCCESS;
    }
    CUresult r = flush_all_batches();
    if (r != CUDA_SUCCESS) return r;
    sync_dev_hw(g_cur_dev);
    callback(hStream, CUDA_SUCCESS, userData);
    return CUDA_SUCCESS;
}
/* Win64 CUstreamBatchMemOpParams. Capture owns a copy of the descriptors,
 * never the flag storage. Validate the entire list before issuing any write. */
static CUresult gcl_batch_mem_dev(CUstream stream, int forced_dev, unsigned count, const void *params, unsigned flags, int v2) {
    if (flags || count >= 256 || (count && !params)) return CUDA_ERROR_INVALID_VALUE;
    if (!count) return CUDA_SUCCESS;
    int dev = g_cur_dev;
    if (forced_dev >= 0) {
        dev = forced_dev;
    } else {
        CUresult brc = (CUresult)gcl_cuda_rs_stream_batch_mem_target((uint64_t)(uintptr_t)stream, g_cur_dev, &dev);
        if (brc != CUDA_SUCCESS) return brc;
    }
    if (dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    const uint8_t *base = (const uint8_t *)params;
    for (unsigned i = 0; i < count; ++i) {
        const uint8_t *e = base + 48U*i;
        uint32_t op, f;
        memcpy(&op,e,4);
        if (op == 6 || op == 3) {
            memcpy(&f,e+4,4);
            if (op == 6 && v2 && f <= 1) continue;
            if (op == 3 && !f) return CUDA_ERROR_NOT_SUPPORTED;
            return CUDA_ERROR_INVALID_VALUE;
        }
        if (op != 1 && op != 2 && op != 4 && op != 5) return CUDA_ERROR_INVALID_VALUE;
        memcpy(&f,e+24,4);
        if (op == 1 || op == 4) {
            if (f & ~0x40000003U) return CUDA_ERROR_INVALID_VALUE;
            if (f & 0x40000000U) return CUDA_ERROR_NOT_SUPPORTED;
        } else if (f > 1) return CUDA_ERROR_INVALID_VALUE;
        uint64_t addr;
        memcpy(&addr,e+8,8);
        void *hp;
        CUresult rc = gcl_stream_flag_lookup(stream,addr,op <= 2 ? 4 : 8,&dev,&hp);
        if (rc != CUDA_SUCCESS) return rc;
    }
    if (gcl_is_capturing(stream)) {
        if (!g_cap_graph || g_cap_graph->dev != dev) return CUDA_ERROR_INVALID_VALUE;
        if (g_cap_graph->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
        size_t bytes = 48U*count;
        void *copy = malloc(bytes);
        if (!copy) return CUDA_ERROR_OUT_OF_MEMORY;
        memcpy(copy,params,bytes);
        uint32_t idx = g_cap_graph->count;
        gcl_capture_push_aux(16,(uint8_t)v2,0,(uintptr_t)copy,bytes,dev,stream);
        g_cap_graph->aux[idx].flags |= GCL_AUX_FLAG_OWNED_SRC;
        return CUDA_SUCCESS;
    }
    for (unsigned i = 0; i < count; ++i) {
        const uint8_t *e = base + 48U*i;
        uint32_t op,f;
        uint64_t addr,val;
        memcpy(&op,e,4);
        CUresult rc;
        if (op == 6) {
            rc = flush_dev_batch(dev);
            if (!rc) rc = sync_dev_hw(dev);
            if (!rc) MemoryBarrier();
        } else {
            memcpy(&addr,e+8,8);
            memcpy(&val,e+16,8);
            memcpy(&f,e+24,4);
            if (op == 1) rc = cuStreamWaitValue32(stream,addr,(uint32_t)val,f);
            else if (op == 2) rc = cuStreamWriteValue32(stream,addr,(uint32_t)val,f);
            else if (op == 4) rc = cuStreamWaitValue64(stream,addr,val,f);
            else if (op == 5) rc = cuStreamWriteValue64(stream,addr,val,f);
            else return CUDA_ERROR_INVALID_VALUE;
        }
        if (rc) return rc;
    }
    return CUDA_SUCCESS;
}
static CUresult gcl_batch_mem(CUstream stream, unsigned count, const void *params, unsigned flags, int v2) {
    return gcl_batch_mem_dev(stream, -1, count, params, flags, v2);
}
static CUresult gcl_replay_mem_batch(const gcl_graph_aux *a, int dev) {
    int saved_dev = g_cur_dev;
    g_cur_dev = dev;
    CUresult rc = gcl_batch_mem_dev(NULL, dev, (unsigned)(a->len/48), (const void *)(uintptr_t)a->src, 0, a->uc);
    g_cur_dev = saved_dev;
    return rc;
}
DLLEXPORT CUresult cuStreamBatchMemOp(CUstream stream, unsigned int count, void *paramArray, unsigned int flags) {
    return gcl_batch_mem(stream,count,paramArray,flags,0);
}
DLLEXPORT CUresult cuStreamBatchMemOp_v2(CUstream stream, unsigned int count, void *paramArray, unsigned int flags) {
    return gcl_batch_mem(stream,count,paramArray,flags,1);
}
DLLEXPORT CUresult cuGraphKernelNodeGetParams(CUgraphNode hNode, void *nodeParams) {
    if (!hNode || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    if (ref->magic != GCL_GNODE_MAGIC || !ref->graph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)ref->graph;
    uint32_t idx = ref->idx;
    if (idx >= g->count || g->aux[idx].kind != 0 || !g->node_fn[idx]) return CUDA_ERROR_INVALID_VALUE;
    CUfunction fn = g->node_fn[idx];
    gcl_kparam kp[256];
    uint32_t nparams = 0U;
    if (gcl_cuda_rs_mod_func_get_params((uint64_t)(uintptr_t)fn, kp, 256U, &nparams) != CUDA_SUCCESS) return CUDA_ERROR_INVALID_HANDLE;
    if (nparams > 256U) nparams = 256U;
    memset(g->node_param_ptrs[idx], 0, sizeof(g->node_param_ptrs[idx]));
    for (uint32_t i = 0; i < nparams; i++) {
        if (kp[i].ord < 64) {
            g->node_param_ptrs[idx][kp[i].ord] = g->nodes[idx].params + kp[i].off;
        }
    }
    struct {
        CUfunction func;
        unsigned int gridDimX, gridDimY, gridDimZ;
        unsigned int blockDimX, blockDimY, blockDimZ;
        unsigned int sharedMemBytes;
        void **kernelParams;
        void **extra;
    } *out = nodeParams;
    out->func = (CUfunction)fn;
    out->gridDimX = g->nodes[idx].grid[0];
    out->gridDimY = g->nodes[idx].grid[1];
    out->gridDimZ = g->nodes[idx].grid[2];
    out->blockDimX = g->nodes[idx].block[0];
    out->blockDimY = g->nodes[idx].block[1];
    out->blockDimZ = g->nodes[idx].block[2];
    out->sharedMemBytes = g->node_dyn_shmem[idx];
    out->kernelParams = g->node_param_ptrs[idx];
    out->extra = NULL;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphKernelNodeGetParams_v2(CUgraphNode hNode, void *nodeParams) {
    CUresult r = cuGraphKernelNodeGetParams(hNode, nodeParams);
    if (r != CUDA_SUCCESS) return r;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    gcl_graph *g = (gcl_graph *)ref->graph;
    struct {
        CUfunction func;
        unsigned int g[3], b[3], sh;
        void **kp, **ex;
        CUfunction kern;
        CUcontext ctx;
    } *out = nodeParams;
    out->kern = out->func;
    out->ctx = (g->dev >= 0 && g->dev < g_ndevs) ? &g_devs[g->dev].ctx_marker : NULL;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphKernelNodeSetParams(CUgraphNode hNode, const void *nodeParams) {
    if (!hNode || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    if (ref->magic != GCL_GNODE_MAGIC || !ref->graph) return CUDA_ERROR_INVALID_VALUE;
    return gcl_apply_kernel_node_params((gcl_graph *)ref->graph, ref->idx, nodeParams, 0);
}
DLLEXPORT CUresult cuGraphKernelNodeSetParams_v2(CUgraphNode hNode, const void *nodeParams) {
    if (!hNode || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    if (ref->magic != GCL_GNODE_MAGIC || !ref->graph) return CUDA_ERROR_INVALID_VALUE;
    return gcl_apply_kernel_node_params((gcl_graph *)ref->graph, ref->idx, nodeParams, 1);
}
DLLEXPORT CUresult cuGraphExecKernelNodeSetParams(CUgraphExec hGraphExec, CUgraphNode hNode, const void *nodeParams) {
    if (!hGraphExec || !hNode || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    gcl_graph *ex = (gcl_graph *)hGraphExec;
    if (ref->magic != GCL_GNODE_MAGIC || !ex->meta || ref->idx >= ex->count ||
        &ex->meta->refs[ref->idx] != ref) return CUDA_ERROR_INVALID_VALUE;
    return gcl_apply_kernel_node_params(ex, ref->idx, nodeParams, 0);
}
DLLEXPORT CUresult cuGraphExecKernelNodeSetParams_v2(CUgraphExec hGraphExec, CUgraphNode hNode, const void *nodeParams) {
    if (!hGraphExec || !hNode || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    gcl_graph *ex = (gcl_graph *)hGraphExec;
    if (ref->magic != GCL_GNODE_MAGIC || !ex->meta || ref->idx >= ex->count ||
        &ex->meta->refs[ref->idx] != ref) return CUDA_ERROR_INVALID_VALUE;
    return gcl_apply_kernel_node_params(ex, ref->idx, nodeParams, 1);
}
DLLEXPORT CUresult cuGraphExecUpdate(CUgraphExec hGraphExec, CUgraph hGraph, CUgraphNode *hErrorNode_out, int *updateResult_out) {
    if (!hGraphExec || !hGraph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *ex = (gcl_graph *)hGraphExec;
    gcl_graph *src = (gcl_graph *)hGraph;
    if (gcl_graph_prof_on()) fprintf(stderr, "[update] %u -> %u\n", ex->count, src->count);
    gcl_rs_graph_exec_update_in uin = {
        ex->count, src->count,
        ex->edge_count, src->edge_count,
        (uint32_t)sizeof(ex->aux[0]),
        (uint32_t)offsetof(gcl_graph_aux, kind),
        (uint32_t)offsetof(gcl_graph_aux, orig_kind),
        0U,
        ex->edges, src->edges,
        (const uint8_t *)ex->aux, (const uint8_t *)src->aux,
        ex->node_stream, src->node_stream,
        ex->node_max_xdep, src->node_max_xdep
    };
    gcl_rs_graph_exec_update_plan uplan;
    if (!gcl_cuda_rs_graph_exec_update_plan(&uin, &uplan))
        return CUDA_ERROR_INVALID_VALUE;
    if (uplan.update_result != GCL_RS_GRAPH_UPDATE_SUCCESS) {
        if (updateResult_out) *updateResult_out = (int)uplan.update_result;
        if (hErrorNode_out) {
            *hErrorNode_out = (uplan.error_node_idx != 0xFFFFFFFFU && src->meta)
                ? (CUgraphNode)&src->meta->refs[uplan.error_node_idx]
                : NULL;
        }
        return (CUresult)uplan.cuda_rc;
    }
    for (uint32_t i = 0; i < ex->count; i++) {
        gcl_graph_aux new_aux;
        if (gcl_aux_dup_src(&new_aux, &src->aux[i]) != 0) {
            return CUDA_ERROR_OUT_OF_MEMORY;
        }
        if (ex->aux[i].orig_kind != 0U) {
            int same = (ex->aux[i].orig_kind == new_aux.kind &&
                        ex->aux[i].uc == new_aux.uc &&
                        ex->aux[i].val32 == new_aux.val32 &&
                        ex->aux[i].dst == new_aux.dst &&
                        ex->aux[i].src == new_aux.src &&
                        ex->aux[i].len == new_aux.len &&
                        ex->aux[i].sp == new_aux.sp &&
                        ex->aux[i].dp == new_aux.dp &&
                        ex->aux[i].w == new_aux.w &&
                        ex->aux[i].h == new_aux.h);
            if (!same) {
                if (gcl_exec_invalidate_seg(ex, i)) { gcl_aux_free_owned(&new_aux); return CUDA_ERROR_UNKNOWN; }
                gcl_aux_free_owned(&ex->aux[i]);
                ex->aux[i] = new_aux;
            } else {
                gcl_aux_free_owned(&new_aux);
            }
            continue;
        }
        gcl_aux_free_owned(&ex->aux[i]);
        ex->aux[i] = new_aux;
        if (src->aux[i].kind == 0) {
            gcl_replace_launch(ex, i, &src->nodes[i]);
            ex->node_fn[i] = src->node_fn[i];
            ex->node_dyn_shmem[i] = src->node_dyn_shmem[i];
        } else if (ex->node_seg_start[i] != 0xFFFFFFFFU) {
            if (gcl_exec_invalidate_seg(ex, i)) return CUDA_ERROR_UNKNOWN;
        }
    }
    watch_va_init();
    if (g_watch_va) { fprintf(stderr, "[WVA API] cuGraphExecUpdate cnt=%u->%u\n", src->count, ex->count); fflush(stderr); }
    if (updateResult_out) *updateResult_out = 0; /* SUCCESS */
    if (hErrorNode_out) *hErrorNode_out = NULL;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphExecUpdate_v2(CUgraphExec hGraphExec, CUgraph hGraph, void *resultInfo) {
    CUgraphNode errNode = NULL; int res = 0;
    CUresult r = cuGraphExecUpdate(hGraphExec, hGraph, &errNode, &res);
    if (resultInfo) {
        struct { int result; CUgraphNode errorNode; CUgraphNode errorFromNode; } *info = resultInfo;
        info->result = res; info->errorNode = errNode; info->errorFromNode = NULL;
    }
    return r;
}
DLLEXPORT CUresult cuGraphGetNodes(CUgraph hGraph, CUgraphNode *nodes, size_t *numNodes) {
    if (!hGraph || !numNodes) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (nodes) {
        size_t n = (*numNodes < g->count) ? *numNodes : g->count;
        for (size_t i = 0; i < n; i++) nodes[i] = (CUgraphNode)&g->meta->refs[i];
    }
    *numNodes = g->count;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphNodeGetType(CUgraphNode hNode, int *type) {
    if (!hNode || !type) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    if (ref->magic != GCL_GNODE_MAGIC || !ref->graph) { *type = 0; return CUDA_SUCCESS; }
    gcl_graph *g = (gcl_graph *)ref->graph;
    if (ref->idx >= g->count) return CUDA_ERROR_INVALID_VALUE;
    uint8_t k = g->aux[ref->idx].orig_kind ? g->aux[ref->idx].orig_kind : g->aux[ref->idx].kind;
    if (k == 0) *type = 0;                     /* KERNEL */
    else if (k == 1 || k == 2 || k == 3 || k == 14 || k == 15 || k == 17) *type = 1; /* MEMCPY */
    else if (k == 4 || k == 7 || k == 8) *type = 2; /* MEMSET */
    else if (k == 5) *type = 3;                /* HOST */
    else if (k == 6) *type = 5;                /* CU_GRAPH_NODE_TYPE_EMPTY */
    else if (k == 9) *type = 7;                /* CU_GRAPH_NODE_TYPE_EVENT_RECORD */
    else if (k == 10) *type = 6;               /* CU_GRAPH_NODE_TYPE_WAIT_EVENT */
    else if (k == 11) *type = 4;               /* CU_GRAPH_NODE_TYPE_GRAPH (child) */
    else if (k == 12) *type = 10;              /* CU_GRAPH_NODE_TYPE_MEM_ALLOC */
    else if (k == 16) *type = 12; /* BATCH_MEM_OP */
    else if (k == 13) *type = 11;              /* CU_GRAPH_NODE_TYPE_MEM_FREE */
    else *type = 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemcpy2D_v2(const void *pCopy) {
    if (!pCopy) return CUDA_ERROR_INVALID_VALUE;
    const struct {
        size_t srcXInBytes, srcY;
        int srcMemoryType;
        const void *srcHost;
        CUdeviceptr srcDevice;
        void *srcArray;
        size_t srcPitch;
        size_t dstXInBytes, dstY;
        int dstMemoryType;
        void *dstHost;
        CUdeviceptr dstDevice;
        void *dstArray;
        size_t dstPitch;
        size_t WidthInBytes, Height;
    } *c = pCopy;
    if (!c->WidthInBytes || !c->Height) return CUDA_SUCCESS;
    gcl_rs_memcpy2d_plan p2d;
    if (!gcl_cuda_rs_plan_memcpy2d(c->WidthInBytes, c->Height, c->srcPitch, c->dstPitch, &p2d))
        return CUDA_ERROR_INVALID_VALUE;
    size_t sp = p2d.src_pitch;
    size_t dp = p2d.dst_pitch;
    int st = c->srcMemoryType;
    int dt = c->dstMemoryType;
    const void *s_raw_host = c->srcHost;
    void *d_raw_host = c->dstHost;
    CUdeviceptr s_raw_dev = c->srcDevice;
    CUdeviceptr d_raw_dev = c->dstDevice;
    if (st == 3 && c->srcArray) {
        const struct { size_t w, h, d; int fmt; unsigned int chans, flags; CUdeviceptr dptr; } *arr = c->srcArray;
        size_t bpe = (size_t)gcl_cuda_rs_array_bpe(arr->fmt);
        st = 2; s_raw_dev = arr->dptr;
        if (!c->srcPitch) sp = arr->w * bpe * arr->chans;
    }
    if (dt == 3 && c->dstArray) {
        const struct { size_t w, h, d; int fmt; unsigned int chans, flags; CUdeviceptr dptr; } *arr = c->dstArray;
        size_t bpe = (size_t)gcl_cuda_rs_array_bpe(arr->fmt);
        dt = 2; d_raw_dev = arr->dptr;
        if (!c->dstPitch) dp = arr->w * bpe * arr->chans;
    }
    if (st == 4) {
        uint64_t s_any = c->srcDevice ? (uint64_t)c->srcDevice : (uint64_t)(uintptr_t)c->srcHost;
        if (s_any && find_buf_cur_first((CUdeviceptr)s_any, &(uint64_t){0})) { st = 2; s_raw_dev = (CUdeviceptr)s_any; }
        else { st = 1; s_raw_host = (const void *)(uintptr_t)s_any; }
    }
    if (dt == 4) {
        uint64_t d_any = c->dstDevice ? (uint64_t)c->dstDevice : (uint64_t)(uintptr_t)c->dstHost;
        if (d_any && find_buf_cur_first((CUdeviceptr)d_any, &(uint64_t){0})) { dt = 2; d_raw_dev = (CUdeviceptr)d_any; }
        else { dt = 1; d_raw_host = (void *)(uintptr_t)d_any; }
    }
    const uint8_t *sh = (const uint8_t *)s_raw_host + c->srcY * sp + c->srcXInBytes;
    uint8_t *dh = (uint8_t *)d_raw_host + c->dstY * dp + c->dstXInBytes;
    CUdeviceptr sd = s_raw_dev + c->srcY * sp + c->srcXInBytes;
    CUdeviceptr dd = d_raw_dev + c->dstY * dp + c->dstXInBytes;
    if (dt == 2) {
        size_t d_span = (c->Height - 1U) * dp + c->WidthInBytes;
        watch_va_xfer("2D", (uint64_t)dd, (st == 1) ? sh : NULL, d_span);
        if (g_watch_va && (uint64_t)dd <= g_watch_va && (uint64_t)dd + d_span > g_watch_va) {
            fprintf(stderr, "[WVA 2DP] s=%llx d=%llx sp=%zu dp=%zu w=%zu h=%zu\n",
                    (unsigned long long)sd, (unsigned long long)dd, sp, dp, c->WidthInBytes, c->Height);
            fflush(stderr);
        }
    }
    if (p2d.is_contiguous) {
        size_t tot = p2d.total_bytes;
        if (st == 1 && dt == 2) return cuMemcpyHtoD_v2(dd, sh, tot);
        if (st == 2 && dt == 1) return cuMemcpyDtoH_v2(dh, sd, tot);
        if (st == 2 && dt == 2) return cuMemcpyDtoD_v2(dd, sd, tot);
        memcpy(dh, sh, tot);
        return CUDA_SUCCESS;
    }
    if (st == 2 && dt == 2) {
        uint32_t ov_plan = gcl_cuda_rs_plan_d2d_2d_overlap((uint64_t)sd, (uint64_t)dd, sp, dp, c->WidthInBytes, c->Height);
        if (ov_plan == 1U) return CUDA_SUCCESS;
        if (ov_plan == 2U) {
            for (size_t i = c->Height; i > 0; i--) {
                size_t y = i - 1U;
                CUresult r = cuMemcpyDtoD_v2(dd + y * dp, sd + y * sp, c->WidthInBytes);
                if (r != CUDA_SUCCESS) return r;
            }
            return CUDA_SUCCESS;
        }
        if (ov_plan == 3U) {
            /* Crossing pitches (or overflow) with overlap: stage rows via temporary device buffer */
            if (c->WidthInBytes <= SIZE_MAX / c->Height) {
                CUdeviceptr tmp = 0;
                CUresult ar = cuMemAlloc_v2(&tmp, c->WidthInBytes * c->Height);
                if (ar != CUDA_SUCCESS) return ar;
                CUresult r = CUDA_SUCCESS;
                for (size_t y = 0; y < c->Height && r == CUDA_SUCCESS; y++) {
                    r = cuMemcpyDtoD_v2(tmp + y * c->WidthInBytes, sd + y * sp, c->WidthInBytes);
                }
                for (size_t y = 0; y < c->Height && r == CUDA_SUCCESS; y++) {
                    r = cuMemcpyDtoD_v2(dd + y * dp, tmp + y * c->WidthInBytes, c->WidthInBytes);
                }
                cuMemFree_v2(tmp);
                return r;
            }
            return CUDA_ERROR_INVALID_VALUE;
        }
        size_t s_span = (c->Height - 1U) * sp + c->WidthInBytes;
        size_t d_span = (c->Height - 1U) * dp + c->WidthInBytes;
        int ce_disjoint = ((uint64_t)sd <= UINT64_MAX - s_span) && ((uint64_t)dd <= UINT64_MAX - d_span) &&
                          ((uint64_t)dd + d_span <= (uint64_t)sd || (uint64_t)sd + s_span <= (uint64_t)dd);
        if (ce_disjoint && !getenv("GCL6_NO_CE2D") &&
            sp <= 0x7fffffffULL && dp <= 0x7fffffffULL &&
            c->WidthInBytes <= 0xffffffffULL && c->Height <= 0xffffffffULL) {
            uint64_t so = 0, doff = 0;
            gcl_drv_buf *bs = find_buf_cur_first(sd, &so);
            gcl_drv_buf *bd = find_buf_cur_first(dd, &doff);
            if (bs && bd && bs->dev == bd->dev) {
                gcl_drv_dev *dc = &g_devs[bs->dev];
                int use_dev_cs = dc->dev_cs_init;
                if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
                if (dc->d2d_q_cnt) { CUresult r = flush_dev_d2d_q(bs->dev); if (r != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return r; } }
                if (dc->w32_cnt) { CUresult r = flush_dev_w32_why(bs->dev, 2); if (r != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return r; } }
                if (dc->nbatch) { CUresult r = flush_dev_batch(bs->dev); if (r != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return r; } }
                struct { uint64_t src_va, dst_va; uint32_t sp, dp, w, h; } d2d = {
                    (uint64_t)sd, (uint64_t)dd, (uint32_t)sp, (uint32_t)dp,
                    (uint32_t)c->WidthInBytes, (uint32_t)c->Height
                };
                            GCL6_VRAM_XFER xf = { GCL6_MAGIC, bs->id, 10U, 1ULL /* async */, sizeof(d2d), (uint64_t)(uintptr_t)&d2d, 0ULL };
                DWORD ret = 0;
                if (gcl_ioctl(dc->h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL) && xf.rep == sizeof(d2d)) {
                    dc->hw_pending = 1;
                    dc->pending_tag = 0U;
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                    return CUDA_SUCCESS;
                }
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
            }
        }
    }
    if (st == 1 && dt == 2 && c->Height > 1U && !getenv("GCL6_NO_CE2D") &&
        dp <= 0x7fffffffULL && c->WidthInBytes <= 0x7fffffffULL && c->Height <= 0xffffffffULL &&
        (c->Height - 1U) <= SIZE_MAX / sp && (c->Height - 1U) * sp <= SIZE_MAX - c->WidthInBytes &&
        (c->Height - 1U) <= SIZE_MAX / dp && (c->Height - 1U) * dp <= SIZE_MAX - c->WidthInBytes) {
        size_t s_span = (c->Height - 1U) * sp + c->WidthInBytes;
        size_t d_span = (c->Height - 1U) * dp + c->WidthInBytes;
        uint64_t doff = 0;
        gcl_drv_buf *bd = find_buf_cur_first(dd, &doff);
        if (bd && doff <= bd->len && d_span <= bd->len - (size_t)doff) {
            if (g_ndevs > 0) {
                CUresult wrc = gcl_wait_host_source_all(sh, s_span);
                if (wrc != CUDA_SUCCESS) return wrc;
            }
            void *real_sh = (void *)sh;
            uint64_t uva = (sp <= 0x7fffffffULL) ? find_uva_any(sh, s_span, bd->dev, &real_sh) : 0ULL;
            if (real_sh != sh) sh = (const uint8_t *)real_sh;
            gcl_drv_dev *dc = &g_devs[bd->dev];
            /* Path 1: Zero-copy 1-syscall CE2 2D DMA directly from pinned UVA host memory */
            if (!dc->sticky_err && uva && sp <= 0x7fffffffULL) {
                LONG64 t0 = qpc_prof_on() ? qp_now() : 0LL;
                int use_dev_cs = dc->dev_cs_init;
                if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
                CUresult prior = CUDA_SUCCESS;
                if (dc->d2d_q_cnt) prior = flush_dev_d2d_q(bd->dev);
                if (prior == CUDA_SUCCESS && dc->w32_cnt) prior = flush_dev_w32_why(bd->dev, 3);
                if (prior == CUDA_SUCCESS && dc->nbatch) prior = flush_dev_batch(bd->dev);
                if (prior != CUDA_SUCCESS) {
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                    return prior;
                }
                _mm_sfence();
                struct { uint64_t src_va, dst_va; uint32_t sp, dp, w, h; } d2d = {
                    uva, (uint64_t)dd, (uint32_t)sp, (uint32_t)dp,
                    (uint32_t)c->WidthInBytes, (uint32_t)c->Height
                };
                GCL6_VRAM_XFER xf = { GCL6_MAGIC, bd->id, 10U, 0ULL /* sync */, sizeof(d2d), (uint64_t)(uintptr_t)&d2d, 0ULL };
                DWORD ret = 0;
                if (gcl_ioctl(dc->h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL) && xf.rep == sizeof(d2d)) {
                    dc->hw_pending = 0;
                    dc->pending_tag = 0U;
                    dc->gr_multi_stream = 0;
                    dc->gr_all_nonblocking = 1;
                    dc->last_gr_stream = 0ULL;
                    dc->um_dirty = 1;
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                    gcl_prof_inc(GCL_PROF_H2D_KMD_COPIES);
                    if (qpc_prof_on()) {
                        InterlockedIncrement64(&g_qp_h2d_cnt);
                        InterlockedAdd64(&g_qp_h2d_bytes, (LONG64)(c->WidthInBytes * c->Height));
                        InterlockedAdd64(&g_qp_h2d_ticks, qp_now() - t0);
                        InterlockedIncrement64(&g_qp_h2d_p_ce2uva);
                    }
                    return CUDA_SUCCESS;
                }
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
            }
            /* Path 2: Unpinned host -> Device via reusable pinned UVA 2D staging buffer (chunked up to 64 MiB) */
            if (!dc->sticky_err && c->WidthInBytes <= (size_t)GCL_STG2D_MAX_BYTES) {
                size_t need = (c->Height <= (size_t)GCL_STG2D_MAX_BYTES / c->WidthInBytes)
                                  ? (c->Height * c->WidthInBytes)
                                  : (size_t)GCL_STG2D_MAX_BYTES;
                gcl_stg2d_ensure(bd->dev, need);
                LONG64 t0 = qpc_prof_on() ? qp_now() : 0LL;
                int use_dev_cs = dc->dev_cs_init;
                if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
                if (dc->stg2d_host && dc->stg2d_pinned && dc->stg2d_va && dc->stg2d_cap >= c->WidthInBytes) {
                    CUresult prior = CUDA_SUCCESS;
                    if (dc->d2d_q_cnt) prior = flush_dev_d2d_q(bd->dev);
                    if (prior == CUDA_SUCCESS && dc->w32_cnt) prior = flush_dev_w32_why(bd->dev, 3);
                    if (prior == CUDA_SUCCESS && dc->nbatch) prior = flush_dev_batch(bd->dev);
                    if (prior != CUDA_SUCCESS) {
                        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                        return prior;
                    }
                    size_t rows_per_chunk = dc->stg2d_cap / c->WidthInBytes;
                    if (rows_per_chunk > c->Height) rows_per_chunk = c->Height;
                    int ok_all = 1;
                    for (size_t y0 = 0; y0 < c->Height; y0 += rows_per_chunk) {
                        size_t ch_h = c->Height - y0;
                        if (ch_h > rows_per_chunk) ch_h = rows_per_chunk;
                        for (size_t r = 0; r < ch_h; r++) {
                            memcpy(dc->stg2d_host + r * c->WidthInBytes, sh + (y0 + r) * sp, c->WidthInBytes);
                        }
                        _mm_sfence();
                        struct { uint64_t src_va, dst_va; uint32_t sp, dp, w, h; } d2d = {
                            dc->stg2d_va, (uint64_t)(dd + y0 * dp), (uint32_t)c->WidthInBytes, (uint32_t)dp,
                            (uint32_t)c->WidthInBytes, (uint32_t)ch_h
                        };
                        GCL6_VRAM_XFER xf = { GCL6_MAGIC, bd->id, 10U, 0ULL /* sync */, sizeof(d2d), (uint64_t)(uintptr_t)&d2d, 0ULL };
                        DWORD ret = 0;
                        if (!gcl_ioctl(dc->h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL) || xf.rep != sizeof(d2d)) {
                            ok_all = 0;
                            break;
                        }
                    }
                    if (ok_all) {
                        dc->hw_pending = 0;
                        dc->pending_tag = 0U;
                        dc->gr_multi_stream = 0;
                        dc->gr_all_nonblocking = 1;
                        dc->last_gr_stream = 0ULL;
                        dc->um_dirty = 1;
                        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                        gcl_prof_inc(GCL_PROF_H2D_KMD_COPIES);
                        if (qpc_prof_on()) {
                            InterlockedIncrement64(&g_qp_h2d_cnt);
                            InterlockedAdd64(&g_qp_h2d_bytes, (LONG64)(c->WidthInBytes * c->Height));
                            InterlockedAdd64(&g_qp_h2d_ticks, qp_now() - t0);
                            InterlockedIncrement64(&g_qp_h2d_p_ce2ring);
                        }
                        return CUDA_SUCCESS;
                    }
                }
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                /* Fallback when UVA pin is unavailable but destination is contiguous (dp == WidthInBytes): pack and 1D HtoD */
                if (dp == c->WidthInBytes && c->Height <= (size_t)GCL_STG2D_MAX_BYTES / c->WidthInBytes) {
                    size_t tot = c->Height * c->WidthInBytes;
                    uint8_t *tmp = (uint8_t *)malloc(tot);
                    if (tmp) {
                        for (size_t y = 0; y < c->Height; y++) {
                            memcpy(tmp + y * c->WidthInBytes, sh + y * sp, c->WidthInBytes);
                        }
                        CUresult r = cuMemcpyHtoD_v2(dd, tmp, tot);
                        free(tmp);
                        return r;
                    }
                }
            }
        }
    }
    if (st == 2 && dt == 1 && c->Height > 1U && !getenv("GCL6_NO_CE2D") &&
        sp <= 0x7fffffffULL && c->WidthInBytes <= 0x7fffffffULL && c->Height <= 0xffffffffULL &&
        (c->Height - 1U) <= SIZE_MAX / sp && (c->Height - 1U) * sp <= SIZE_MAX - c->WidthInBytes &&
        (c->Height - 1U) <= SIZE_MAX / dp && (c->Height - 1U) * dp <= SIZE_MAX - c->WidthInBytes) {
        size_t s_span = (c->Height - 1U) * sp + c->WidthInBytes;
        size_t d_span = (c->Height - 1U) * dp + c->WidthInBytes;
        uint64_t so = 0;
        gcl_drv_buf *bs = find_buf_cur_first(sd, &so);
        if (bs && so <= bs->len && s_span <= bs->len - (size_t)so) {
            void *real_dh = dh;
            uint64_t uva = (dp <= 0x7fffffffULL) ? find_uva_any(dh, d_span, bs->dev, &real_dh) : 0ULL;
            if (real_dh != dh) dh = (uint8_t *)real_dh;
            gcl_drv_dev *dc = &g_devs[bs->dev];
            /* Path 1: Zero-copy 1-syscall CE2 2D DMA directly into pinned UVA host memory */
            if (!dc->sticky_err && uva && dp <= 0x7fffffffULL) {
                LONG64 t0 = qpc_prof_on() ? qp_now() : 0LL;
                int use_dev_cs = dc->dev_cs_init;
                if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
                CUresult prior = CUDA_SUCCESS;
                if (dc->d2d_q_cnt) prior = flush_dev_d2d_q(bs->dev);
                if (prior == CUDA_SUCCESS && dc->w32_cnt) prior = flush_dev_w32_why(bs->dev, 4);
                if (prior == CUDA_SUCCESS && dc->nbatch) prior = flush_dev_batch(bs->dev);
                if (prior != CUDA_SUCCESS) {
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                    return prior;
                }
                struct { uint64_t src_va, dst_va; uint32_t sp, dp, w, h; } d2d = {
                    (uint64_t)sd, uva, (uint32_t)sp, (uint32_t)dp,
                    (uint32_t)c->WidthInBytes, (uint32_t)c->Height
                };
                GCL6_VRAM_XFER xf = { GCL6_MAGIC, bs->id, 10U, 0ULL /* sync */, sizeof(d2d), (uint64_t)(uintptr_t)&d2d, 0ULL };
                DWORD ret = 0;
                if (gcl_ioctl(dc->h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL) && xf.rep == sizeof(d2d)) {
                    MemoryBarrier();
                    dc->hw_pending = 0;
                    dc->pending_tag = 0U;
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                    gcl_prof_inc(GCL_PROF_D2H_KMD_COPIES);
                    if (qpc_prof_on()) {
                        InterlockedIncrement64(&g_qp_d2h_cnt);
                        InterlockedAdd64(&g_qp_d2h_bytes, (LONG64)(c->WidthInBytes * c->Height));
                        InterlockedAdd64(&g_qp_d2h_ticks, qp_now() - t0);
                    }
                    return CUDA_SUCCESS;
                }
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
            }
            /* Path 2: Device -> unpinned host via reusable pinned UVA 2D staging buffer (chunked up to 64 MiB) */
            if (!dc->sticky_err && c->WidthInBytes <= (size_t)GCL_STG2D_MAX_BYTES) {
                size_t need = (c->Height <= (size_t)GCL_STG2D_MAX_BYTES / c->WidthInBytes)
                                  ? (c->Height * c->WidthInBytes)
                                  : (size_t)GCL_STG2D_MAX_BYTES;
                gcl_stg2d_ensure(bs->dev, need);
                LONG64 t0 = qpc_prof_on() ? qp_now() : 0LL;
                int use_dev_cs = dc->dev_cs_init;
                if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
                if (dc->stg2d_host && dc->stg2d_pinned && dc->stg2d_va && dc->stg2d_cap >= c->WidthInBytes) {
                    CUresult prior = CUDA_SUCCESS;
                    if (dc->d2d_q_cnt) prior = flush_dev_d2d_q(bs->dev);
                    if (prior == CUDA_SUCCESS && dc->w32_cnt) prior = flush_dev_w32_why(bs->dev, 4);
                    if (prior == CUDA_SUCCESS && dc->nbatch) prior = flush_dev_batch(bs->dev);
                    if (prior != CUDA_SUCCESS) {
                        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                        return prior;
                    }
                    size_t rows_per_chunk = dc->stg2d_cap / c->WidthInBytes;
                    if (rows_per_chunk > c->Height) rows_per_chunk = c->Height;
                    int ok_all = 1;
                    for (size_t y0 = 0; y0 < c->Height; y0 += rows_per_chunk) {
                        size_t ch_h = c->Height - y0;
                        if (ch_h > rows_per_chunk) ch_h = rows_per_chunk;
                        struct { uint64_t src_va, dst_va; uint32_t sp, dp, w, h; } d2d = {
                            (uint64_t)(sd + y0 * sp), dc->stg2d_va, (uint32_t)sp, (uint32_t)c->WidthInBytes,
                            (uint32_t)c->WidthInBytes, (uint32_t)ch_h
                        };
                        GCL6_VRAM_XFER xf = { GCL6_MAGIC, bs->id, 10U, 0ULL /* sync */, sizeof(d2d), (uint64_t)(uintptr_t)&d2d, 0ULL };
                        DWORD ret = 0;
                        if (!gcl_ioctl(dc->h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL) || xf.rep != sizeof(d2d)) {
                            ok_all = 0;
                            break;
                        }
                        MemoryBarrier();
                        for (size_t r = 0; r < ch_h; r++) {
                            memcpy(dh + (y0 + r) * dp, dc->stg2d_host + r * c->WidthInBytes, c->WidthInBytes);
                        }
                    }
                    if (ok_all) {
                        dc->hw_pending = 0;
                        dc->pending_tag = 0U;
                        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                        gcl_prof_inc(GCL_PROF_D2H_KMD_COPIES);
                        if (qpc_prof_on()) {
                            InterlockedIncrement64(&g_qp_d2h_cnt);
                            InterlockedAdd64(&g_qp_d2h_bytes, (LONG64)(c->WidthInBytes * c->Height));
                            InterlockedAdd64(&g_qp_d2h_ticks, qp_now() - t0);
                        }
                        return CUDA_SUCCESS;
                    }
                }
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
            }
        }
    }
    for (size_t y = 0; y < c->Height; y++) {
        CUresult r = CUDA_SUCCESS;
        if (st == 1 && dt == 2) r = cuMemcpyHtoD_v2(dd + y * dp, sh + y * sp, c->WidthInBytes);
        else if (st == 2 && dt == 1) r = cuMemcpyDtoH_v2(dh + y * dp, sd + y * sp, c->WidthInBytes);
        else if (st == 2 && dt == 2) r = cuMemcpyDtoD_v2(dd + y * dp, sd + y * sp, c->WidthInBytes);
        else memcpy(dh + y * dp, sh + y * sp, c->WidthInBytes);
        if (r != CUDA_SUCCESS) return r;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemcpy2DAsync_v2(const void *pCopy, CUstream hStream) {
    if (gcl_is_capturing(hStream) && pCopy) {
        if (!g_cap_graph || g_cap_graph->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
        const struct {
            size_t srcXInBytes, srcY; int srcMemoryType; const void *srcHost; CUdeviceptr srcDevice; void *srcArray; size_t srcPitch;
            size_t dstXInBytes, dstY; int dstMemoryType; void *dstHost; CUdeviceptr dstDevice; void *dstArray; size_t dstPitch;
            size_t WidthInBytes, Height;
        } *c = pCopy;
        if (!c->WidthInBytes || !c->Height) return CUDA_SUCCESS;
        gcl_rs_memcpy2d_plan p2d;
        if (!gcl_cuda_rs_plan_memcpy2d(c->WidthInBytes, c->Height, c->srcPitch, c->dstPitch, &p2d))
            return CUDA_ERROR_INVALID_VALUE;
        size_t sp = p2d.src_pitch;
        size_t dp = p2d.dst_pitch;
        int st = c->srcMemoryType, dt = c->dstMemoryType;
        const void *s_raw_host = c->srcHost;
        void *d_raw_host = c->dstHost;
        CUdeviceptr s_raw_dev = c->srcDevice;
        CUdeviceptr d_raw_dev = c->dstDevice;
        if (st == 4) {
            uint64_t s_any = c->srcDevice ? (uint64_t)c->srcDevice : (uint64_t)(uintptr_t)c->srcHost;
            if (s_any && find_buf_cur_first((CUdeviceptr)s_any, &(uint64_t){0})) { st = 2; s_raw_dev = (CUdeviceptr)s_any; }
            else { st = 1; s_raw_host = (const void *)(uintptr_t)s_any; }
        }
        if (dt == 4) {
            uint64_t d_any = c->dstDevice ? (uint64_t)c->dstDevice : (uint64_t)(uintptr_t)c->dstHost;
            if (d_any && find_buf_cur_first((CUdeviceptr)d_any, &(uint64_t){0})) { dt = 2; d_raw_dev = (CUdeviceptr)d_any; }
            else { dt = 1; d_raw_host = (void *)(uintptr_t)d_any; }
        }
        if ((st != 1 && st != 2) || (dt != 1 && dt != 2)) return CUDA_ERROR_NOT_SUPPORTED;
        uint64_t src = (st == 1) ? (uint64_t)(uintptr_t)((const uint8_t *)s_raw_host + c->srcY * sp + c->srcXInBytes)
                                 : (uint64_t)(s_raw_dev + c->srcY * sp + c->srcXInBytes);
        uint64_t dst = (dt == 1) ? (uint64_t)(uintptr_t)((uint8_t *)d_raw_host + c->dstY * dp + c->dstXInBytes)
                                 : (uint64_t)(d_raw_dev + c->dstY * dp + c->dstXInBytes);
        if (dt == 2) {
            size_t d_span = (c->Height - 1U) * dp + c->WidthInBytes;
            watch_va_xfer("2DA", dst, (st == 1) ? (const void *)(uintptr_t)src : NULL, d_span);
        }
        if (p2d.is_contiguous) {
            if (st == 1 && dt == 1) {
                memcpy((void *)(uintptr_t)dst, (const void *)(uintptr_t)src, p2d.total_bytes);
                return CUDA_SUCCESS;
            }
            uint8_t kind = (st == 2 && dt == 2) ? 1 : ((st == 2 && dt == 1) ? 2 : 3);
            if (kind == 3) return gcl_capture_push_h2d_snapshot(dst, (const void *)(uintptr_t)src, p2d.total_bytes, g_cur_dev, hStream);
            gcl_capture_push_aux(kind, 0, dst, src, p2d.total_bytes, g_cur_dev, hStream);
        } else {
            uint32_t idx = g_cap_graph->count++;
            g_cap_graph->dev = g_cur_dev;
            gcl_graph_aux *a = &g_cap_graph->aux[idx];
            memset(a, 0, sizeof(*a));
            a->kind = 14;
            a->uc = (uint8_t)((st & 0xFU) | ((dt & 0xFU) << 4));
            a->dst = dst; a->src = src; a->len = c->WidthInBytes * c->Height;
            a->sp = (uint32_t)sp; a->dp = (uint32_t)dp; a->w = (uint32_t)c->WidthInBytes; a->h = (uint32_t)c->Height;
            if (st == 1 && dt == 2 && src && a->len > 0 && a->len <= (64ULL * 1024ULL * 1024ULL) &&
                !gcl_graph_pinned_src(a->src, a->sp, a->w, a->h, g_cur_dev)) {
                uint8_t *snap = (uint8_t *)malloc(a->len);
                if (!snap) { g_cap_graph->count--; return CUDA_ERROR_OUT_OF_MEMORY; }
                for (uint32_t y = 0; y < a->h; y++) {
                    memcpy(snap + (size_t)y * a->w, (const uint8_t *)(uintptr_t)src + (size_t)y * a->sp, a->w);
                }
                a->src = (uint64_t)(uintptr_t)snap;
                a->sp = a->w;
                a->flags |= GCL_AUX_FLAG_OWNED_SRC;
            }
            gcl_cap_record_stream_node(idx, hStream);
            if (g_cap_graph->meta) g_cap_graph->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g_cap_graph };
        }
        return CUDA_SUCCESS;
    }
    return cuMemcpy2D_v2(pCopy);
}
DLLEXPORT CUresult cuTensorMapEncodeTiled(void *tm, int dt, unsigned r, void *ga, const uint64_t *gd, const uint64_t *gs, const uint32_t *bd, const uint32_t *es, int i, int sw, int lp, int of) {
    (void)tm;(void)dt;(void)r;(void)ga;(void)gd;(void)gs;(void)bd;(void)es;(void)i;(void)sw;(void)lp;(void)of;
    return CUDA_ERROR_NOT_SUPPORTED;
}
DLLEXPORT CUresult cuTensorMapEncodeIm2col(void *tm, int dt, unsigned r, void *ga, const uint64_t *gd, const uint64_t *gs, const int *lp, const int *up, unsigned ch, unsigned ph, const uint32_t *es, int i, int sw, int lpo, int of) {
    (void)tm;(void)dt;(void)r;(void)ga;(void)gd;(void)gs;(void)lp;(void)up;(void)ch;(void)ph;(void)es;(void)i;(void)sw;(void)lpo;(void)of;
    return CUDA_ERROR_NOT_SUPPORTED;
}
DLLEXPORT CUresult cuTensorMapReplaceAddress(void *tm, void *ga) {
    (void)tm;(void)ga;
    return CUDA_ERROR_NOT_SUPPORTED;
}
/* CUDA 12.4-13.x Green Contexts & Device Resources (universal SM resource query for cuBLAS 13.x+) */
static CUresult gcl_fill_dev_resource(int dev, void *res, int type) {
    if (!res || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    if (type == 1 /* CU_DEV_RESOURCE_TYPE_SM */) {
        uint8_t *p = (uint8_t *)res;
        memset(p, 0, 120);
        *(uint32_t *)(p + 0) = 1U; /* CU_DEV_RESOURCE_TYPE_SM */
        /* CUdevResource_st: type(4) + _internal_padding[92] -> CUdevSmResource at offset 96 */
        uint32_t sm = (g_devs[dev].sm_count > 0) ? (uint32_t)g_devs[dev].sm_count : 16U;
        *(uint32_t *)(p + 96)  = sm; /* smCount */
        *(uint32_t *)(p + 100) = 2U; /* minSmPartitionSize */
        *(uint32_t *)(p + 104) = 2U; /* smCoscheduledAlignment */
        *(uint32_t *)(p + 108) = 0U; /* flags */
        *(uint32_t *)(p + 112) = 0U; /* localityDomainId */
        return CUDA_SUCCESS;
    }
    return CUDA_ERROR_NOT_SUPPORTED;
}
DLLEXPORT CUresult cuDeviceGetDevResource(CUdevice dev, void *res, int type) { return gcl_fill_dev_resource(dev, res, type); }
DLLEXPORT CUresult cuCtxGetDevResource(CUcontext ctx, void *res, int type) { return gcl_fill_dev_resource(ctx_to_dev(ctx), res, type); }
DLLEXPORT CUresult cuGreenCtxGetDevResource(void *gctx, void *res, int type) { (void)gctx; return gcl_fill_dev_resource(g_cur_dev, res, type); }
DLLEXPORT CUresult cuGreenCtxGetId(void *gctx, unsigned long long *id) { (void)gctx; if (id) *id = 0ULL; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuDevSmResourceSplitByCount(void *out, unsigned int *nb, const void *in, void *rem, unsigned int flags, unsigned int minCnt) { (void)out;(void)nb;(void)in;(void)rem;(void)flags;(void)minCnt; return CUDA_ERROR_NOT_SUPPORTED; }
DLLEXPORT CUresult cuDevResourceGenerateDesc(void *phDesc, void *res, unsigned int nb) { (void)phDesc;(void)res;(void)nb; return CUDA_ERROR_NOT_SUPPORTED; }
DLLEXPORT CUresult cuGreenCtxCreate(void **phCtx, void *desc, CUdevice dev, unsigned int flags) { (void)phCtx;(void)desc;(void)dev;(void)flags; return CUDA_ERROR_NOT_SUPPORTED; }
DLLEXPORT CUresult cuGreenCtxDestroy(void *hCtx) { (void)hCtx; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuGreenCtxRecordEvent(void *hCtx, CUevent hEvent) { (void)hCtx;(void)hEvent; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuGreenCtxWaitEvent(void *hCtx, CUevent hEvent) { (void)hCtx;(void)hEvent; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuGreenCtxStreamCreate(CUstream *phStream, void *gctx, unsigned int flags, int priority) { (void)phStream;(void)gctx;(void)flags;(void)priority; return CUDA_ERROR_NOT_SUPPORTED; }
DLLEXPORT CUresult cuCtxFromGreenCtx(CUcontext *pCtx, void *hCtx) {
    (void)hCtx;
    return cuCtxGetCurrent(pCtx);
}
DLLEXPORT CUresult cuStreamGetGreenCtx(CUstream hStream, void **phCtx) {
    (void)hStream;
    if (phCtx) *phCtx = NULL;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamGetDevResource(CUstream hStream, void *res, int type) {
    return gcl_fill_dev_resource(gcl_stream_dev(hStream), res, type);
}
DLLEXPORT CUresult cuMemPrefetchAsync(CUdeviceptr devPtr, size_t count, CUdevice dstDevice, CUstream hStream) {
    (void)devPtr; (void)count; (void)dstDevice; (void)hStream;
    return CUDA_SUCCESS;
}

/* ===== P1: Module / Function / Library Introspection ===== */
DLLEXPORT CUresult cuFuncGetModule(CUmodule *hmod, CUfunction hfunc) {
    if (!hmod || !hfunc) return CUDA_ERROR_INVALID_VALUE;
    gcl_rs_func_info fi;
    CUresult r = (CUresult)gcl_cuda_rs_mod_func_get_info((uint64_t)(uintptr_t)hfunc, &fi);
    if (r != CUDA_SUCCESS) return r;
    *hmod = (CUmodule)(uintptr_t)fi.mod_handle;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuFuncIsLoaded(int *state, CUfunction function) {
    if (!state || !function) return CUDA_ERROR_INVALID_VALUE;
    gcl_rs_func_info fi;
    CUresult r = (CUresult)gcl_cuda_rs_mod_func_get_info((uint64_t)(uintptr_t)function, &fi);
    if (r != CUDA_SUCCESS) return r;
    *state = fi.prog_id ? 1 : 0; /* 1 = CU_FUNCTION_LOADING_STATE_LOADED */
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuFuncLoad(CUfunction function) {
    if (!function) return CUDA_ERROR_INVALID_VALUE;
    return ensure_prog_loaded(function);
}
DLLEXPORT CUresult cuFuncGetParamCount(int *count, CUfunction func) {
    if (!count || !func) return CUDA_ERROR_INVALID_VALUE;
    gcl_kparam kp[256];
    uint32_t np = 0U;
    CUresult r = (CUresult)gcl_cuda_rs_mod_func_get_params((uint64_t)(uintptr_t)func, kp, 256U, &np);
    if (r != CUDA_SUCCESS) return r;
    if (np > 256U) np = 256U;
    int max_ord = -1;
    for (uint32_t i = 0; i < np; i++) {
        if ((int)kp[i].ord > max_ord) max_ord = (int)kp[i].ord;
    }
    *count = (max_ord >= 0) ? (max_ord + 1) : 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuFuncGetParamInfo(CUfunction func, size_t paramIndex, size_t *paramOffset, size_t *paramSize) {
    if (!func) return CUDA_ERROR_INVALID_VALUE;
    gcl_kparam kp[256];
    uint32_t np = 0U;
    CUresult r = (CUresult)gcl_cuda_rs_mod_func_get_params((uint64_t)(uintptr_t)func, kp, 256U, &np);
    if (r != CUDA_SUCCESS) return r;
    if (np > 256U) np = 256U;
    for (uint32_t i = 0; i < np; i++) {
        if ((size_t)kp[i].ord == paramIndex) {
            if (paramOffset) *paramOffset = (size_t)kp[i].off;
            if (paramSize) *paramSize = (size_t)kp[i].sz;
            return CUDA_SUCCESS;
        }
    }
    return CUDA_ERROR_INVALID_VALUE;
}
DLLEXPORT CUresult cuKernelGetParamCount(int *count, CUfunction kernel) {
    return cuFuncGetParamCount(count, kernel);
}
DLLEXPORT CUresult cuKernelGetParamInfo(CUfunction kernel, size_t paramIndex, size_t *paramOffset, size_t *paramSize) {
    return cuFuncGetParamInfo(kernel, paramIndex, paramOffset, paramSize);
}
DLLEXPORT CUresult cuLibraryGetKernelCount(unsigned int *count, CUmodule lib) {
    if (!count || !lib) return CUDA_ERROR_INVALID_VALUE;
    uint64_t hm = (uint64_t)(uintptr_t)lib;
    gcl_rs_mod_info mi;
    CUresult r = (CUresult)gcl_cuda_rs_mod_get_info(hm, &mi);
    if (r != CUDA_SUCCESS) return r;
    if (!mi.cubin_ptr && mi.comp_buf_ptr) {
        mod_ensure_cubin(lib);
        if (gcl_cuda_rs_mod_get_info(hm, &mi) != CUDA_SUCCESS) return CUDA_ERROR_INVALID_HANDLE;
    }
    if (!mi.cubin_ptr) { *count = 0; return CUDA_SUCCESS; }
    if (!mi.sh_built) {
        mod_build_sh_ht(lib);
        if (gcl_cuda_rs_mod_get_info(hm, &mi) != CUDA_SUCCESS) return CUDA_ERROR_INVALID_HANDLE;
    }
    *count = mi.text_cnt;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuLibraryEnumerateKernels(CUfunction *kernels, unsigned int numKernels, CUmodule lib) {
    if (!lib || (numKernels && !kernels)) return CUDA_ERROR_INVALID_VALUE;
    uint64_t hm = (uint64_t)(uintptr_t)lib;
    gcl_rs_mod_info mi;
    CUresult r = (CUresult)gcl_cuda_rs_mod_get_info(hm, &mi);
    if (r != CUDA_SUCCESS) return r;
    if (!mi.cubin_ptr && mi.comp_buf_ptr) {
        mod_ensure_cubin(lib);
        if (gcl_cuda_rs_mod_get_info(hm, &mi) != CUDA_SUCCESS) return CUDA_ERROR_INVALID_HANDLE;
    }
    if (!mi.cubin_ptr || !numKernels) return CUDA_SUCCESS;
    if (!mi.sh_built) {
        mod_build_sh_ht(lib);
        if (gcl_cuda_rs_mod_get_info(hm, &mi) != CUDA_SUCCESS) return CUDA_ERROR_INVALID_HANDLE;
    }
    const uint8_t *b = (const uint8_t *)(uintptr_t)mi.cubin_ptr;
    const Elf64_Ehdr *eh = (const Elf64_Ehdr *)b;
    const Elf64_Shdr *sh = (const Elf64_Shdr *)(b + eh->e_shoff);
    const char *shstr = (const char *)(b + sh[eh->e_shstrndx].sh_offset);
    unsigned int found = 0;
    for (uint32_t i = 0; i < (uint32_t)eh->e_shnum && found < numKernels; i++) {
        const char *nm = shstr + sh[i].sh_name;
        if (nm[0] == '.' && nm[1] == 't' && nm[2] == 'e' && nm[3] == 'x' && nm[4] == 't' && nm[5] == '.') {
            CUfunction fn = NULL;
            if (cuModuleGetFunction(&fn, lib, nm + 6) == CUDA_SUCCESS && fn) {
                kernels[found++] = fn;
            }
        }
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuLibraryLoadFromFile(CUmodule *library, const char *fileName, void *jitOpts, void *jitVals, unsigned int nJit, void *libOpts, void *libVals, unsigned int nLib) {
    (void)jitOpts; (void)jitVals; (void)nJit; (void)libOpts; (void)libVals; (void)nLib;
    if (!library || !fileName || !fileName[0]) return CUDA_ERROR_INVALID_VALUE;
    FILE *fp = fopen(fileName, "rb");
    if (!fp) return CUDA_ERROR_NOT_FOUND;
    if (fseek(fp, 0, SEEK_END) != 0) { fclose(fp); return CUDA_ERROR_UNKNOWN; }
    long fsz = ftell(fp);
    if (fsz <= 0) { fclose(fp); return CUDA_ERROR_INVALID_IMAGE; }
    if (fseek(fp, 0, SEEK_SET) != 0) { fclose(fp); return CUDA_ERROR_UNKNOWN; }
    uint8_t *buf = (uint8_t *)malloc((size_t)fsz);
    if (!buf) { fclose(fp); return CUDA_ERROR_OUT_OF_MEMORY; }
    size_t nread = fread(buf, 1, (size_t)fsz, fp);
    fclose(fp);
    if (nread != (size_t)fsz) { free(buf); return CUDA_ERROR_UNKNOWN; }
    CUresult r = cuModuleLoadData(library, buf);
    if (r == CUDA_SUCCESS && *library) {
        uint64_t hm = (uint64_t)(uintptr_t)(*library);
        gcl_rs_mod_info mi;
        if (gcl_cuda_rs_mod_get_info(hm, &mi) == CUDA_SUCCESS &&
            mi.cubin_ptr && !mi.owns_mem &&
            (const uint8_t *)(uintptr_t)mi.cubin_ptr >= buf &&
            (const uint8_t *)(uintptr_t)mi.cubin_ptr < buf + (size_t)fsz) {
            size_t copy_len = mi.cubin_len ? mi.cubin_len : (size_t)(buf + (size_t)fsz - (const uint8_t *)(uintptr_t)mi.cubin_ptr);
            if ((const uint8_t *)(uintptr_t)mi.cubin_ptr == buf) {
                (void)gcl_cuda_rs_mod_set_cubin(hm, (uint64_t)(uintptr_t)buf, copy_len, 1);
                buf = NULL; /* ownership transferred */
            } else {
                uint8_t *cp = (uint8_t *)malloc(copy_len);
                if (cp) {
                    memcpy(cp, (const void *)(uintptr_t)mi.cubin_ptr, copy_len);
                    (void)gcl_cuda_rs_mod_set_cubin(hm, (uint64_t)(uintptr_t)cp, copy_len, 1);
                }
            }
        }
    }
    if (buf) free(buf);
    return r;
}

/* ===== P1: Memory 2D Unaligned / MemsetD2D / Memcpy3D ===== */
DLLEXPORT CUresult cuMemcpy2DUnaligned_v2(const void *pCopy) {
    return cuMemcpy2D_v2(pCopy);
}
DLLEXPORT CUresult cuMemcpy2DUnaligned(const void *pCopy) {
    return cuMemcpy2D_v2(pCopy);
}
DLLEXPORT CUresult cuMemsetD2D8_v2(CUdeviceptr dstDevice, size_t dstPitch, unsigned char uc, size_t Width, size_t Height) {
    if (!Width || !Height) return CUDA_SUCCESS;
    int32_t contig = 0; uint64_t total_elems = 0;
    if (!gcl_cuda_rs_plan_memset2d((uint64_t)dstDevice, dstPitch, Width, Height, 1U, &contig, &total_elems))
        return CUDA_ERROR_INVALID_VALUE;
    if (g_ndevs && g_devs[g_cur_dev].nbatch) flush_dev_batch(g_cur_dev);
    if (contig) {
        return cuMemsetD8_v2(dstDevice, uc, (size_t)total_elems);
    }
    for (size_t y = 0; y < Height; y++) {
        CUresult r = cuMemsetD8_v2(dstDevice + y * dstPitch, uc, Width);
        if (r != CUDA_SUCCESS) return r;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemsetD2D8(CUdeviceptr dstDevice, size_t dstPitch, unsigned char uc, size_t Width, size_t Height) {
    return cuMemsetD2D8_v2(dstDevice, dstPitch, uc, Width, Height);
}
DLLEXPORT CUresult cuMemsetD2D8Async(CUdeviceptr dstDevice, size_t dstPitch, unsigned char uc, size_t Width, size_t Height, CUstream hStream) {
    if (!Width || !Height) return CUDA_SUCCESS;
    int32_t contig = 0; uint64_t total_elems = 0;
    if (!gcl_cuda_rs_plan_memset2d((uint64_t)dstDevice, dstPitch, Width, Height, 1U, &contig, &total_elems))
        return CUDA_ERROR_INVALID_VALUE;
    if (gcl_is_capturing(hStream)) {
        if (contig) gcl_capture_push_aux(4, uc, (uint64_t)dstDevice, 0, (size_t)total_elems, g_cur_dev, hStream);
        else gcl_capture_push_memset2d(4, (uint32_t)uc, (uint64_t)dstDevice, dstPitch, Width, Height, g_cur_dev, hStream);
        return CUDA_SUCCESS;
    }
    if (contig) return cuMemsetD8_impl(dstDevice, uc, (size_t)total_elems, hStream, 1);
    for (size_t y = 0; y < Height; y++) {
        CUresult r = cuMemsetD8_impl(dstDevice + y * dstPitch, uc, Width, hStream, 1);
        if (r != CUDA_SUCCESS) return r;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemsetD2D16_v2(CUdeviceptr dstDevice, size_t dstPitch, unsigned short us, size_t Width, size_t Height) {
    if (!Width || !Height) return CUDA_SUCCESS;
    int32_t contig = 0; uint64_t total_elems = 0;
    if (!gcl_cuda_rs_plan_memset2d((uint64_t)dstDevice, dstPitch, Width, Height, 2U, &contig, &total_elems))
        return CUDA_ERROR_INVALID_VALUE;
    if (g_ndevs && g_devs[g_cur_dev].nbatch) flush_dev_batch(g_cur_dev);
    if (contig) {
        return cuMemsetD16_v2(dstDevice, us, (size_t)total_elems);
    }
    for (size_t y = 0; y < Height; y++) {
        CUresult r = cuMemsetD16_v2(dstDevice + y * dstPitch, us, Width);
        if (r != CUDA_SUCCESS) return r;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemsetD2D16(CUdeviceptr dstDevice, size_t dstPitch, unsigned short us, size_t Width, size_t Height) {
    return cuMemsetD2D16_v2(dstDevice, dstPitch, us, Width, Height);
}
DLLEXPORT CUresult cuMemsetD2D16Async(CUdeviceptr dstDevice, size_t dstPitch, unsigned short us, size_t Width, size_t Height, CUstream hStream) {
    if (!Width || !Height) return CUDA_SUCCESS;
    int32_t contig = 0; uint64_t total_elems = 0;
    if (!gcl_cuda_rs_plan_memset2d((uint64_t)dstDevice, dstPitch, Width, Height, 2U, &contig, &total_elems))
        return CUDA_ERROR_INVALID_VALUE;
    if (gcl_is_capturing(hStream)) {
        if (contig) gcl_capture_push_aux32(7, (uint32_t)us, (uint64_t)dstDevice, 0, (size_t)total_elems, g_cur_dev, hStream);
        else gcl_capture_push_memset2d(7, (uint32_t)us, (uint64_t)dstDevice, dstPitch, Width, Height, g_cur_dev, hStream);
        return CUDA_SUCCESS;
    }
    if (contig) return cuMemsetD16_impl(dstDevice, us, (size_t)total_elems, hStream, 1);
    for (size_t y = 0; y < Height; y++) {
        CUresult r = cuMemsetD16_impl(dstDevice + y * dstPitch, us, Width, hStream, 1);
        if (r != CUDA_SUCCESS) return r;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemsetD2D32_v2(CUdeviceptr dstDevice, size_t dstPitch, unsigned int ui, size_t Width, size_t Height) {
    if (!Width || !Height) return CUDA_SUCCESS;
    int32_t contig = 0; uint64_t total_elems = 0;
    if (!gcl_cuda_rs_plan_memset2d((uint64_t)dstDevice, dstPitch, Width, Height, 4U, &contig, &total_elems))
        return CUDA_ERROR_INVALID_VALUE;
    if (g_ndevs && g_devs[g_cur_dev].nbatch) flush_dev_batch(g_cur_dev);
    if (contig) {
        return cuMemsetD32_v2(dstDevice, ui, (size_t)total_elems);
    }
    for (size_t y = 0; y < Height; y++) {
        CUresult r = cuMemsetD32_v2(dstDevice + y * dstPitch, ui, Width);
        if (r != CUDA_SUCCESS) return r;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemsetD2D32(CUdeviceptr dstDevice, size_t dstPitch, unsigned int ui, size_t Width, size_t Height) {
    return cuMemsetD2D32_v2(dstDevice, dstPitch, ui, Width, Height);
}
DLLEXPORT CUresult cuMemsetD2D32Async(CUdeviceptr dstDevice, size_t dstPitch, unsigned int ui, size_t Width, size_t Height, CUstream hStream) {
    if (!Width || !Height) return CUDA_SUCCESS;
    int32_t contig = 0; uint64_t total_elems = 0;
    if (!gcl_cuda_rs_plan_memset2d((uint64_t)dstDevice, dstPitch, Width, Height, 4U, &contig, &total_elems))
        return CUDA_ERROR_INVALID_VALUE;
    if (gcl_is_capturing(hStream)) {
        if (contig) gcl_capture_push_aux32(8, ui, (uint64_t)dstDevice, 0, (size_t)total_elems, g_cur_dev, hStream);
        else gcl_capture_push_memset2d(8, ui, (uint64_t)dstDevice, dstPitch, Width, Height, g_cur_dev, hStream);
        return CUDA_SUCCESS;
    }
    if (contig) return cuMemsetD32_impl(dstDevice, ui, (size_t)total_elems, hStream, 1);
    for (size_t y = 0; y < Height; y++) {
        CUresult r = cuMemsetD32_impl(dstDevice + y * dstPitch, ui, Width, hStream, 1);
        if (r != CUDA_SUCCESS) return r;
    }
    return CUDA_SUCCESS;
}
typedef struct {
    size_t srcXInBytes, srcY, srcZ, srcLOD;
    int srcMemoryType;
    const void *srcHost;
    CUdeviceptr srcDevice;
    void *srcArray;
    void *reserved0;
    size_t srcPitch, srcHeight;
    size_t dstXInBytes, dstY, dstZ, dstLOD;
    int dstMemoryType;
    void *dstHost;
    CUdeviceptr dstDevice;
    void *dstArray;
    void *reserved1;
    size_t dstPitch, dstHeight;
    size_t WidthInBytes, Height, Depth;
} gcl_cuda_memcpy3d;
DLLEXPORT CUresult cuMemcpy3D_v2(const void *pCopy) {
    if (!pCopy) return CUDA_ERROR_INVALID_VALUE;
    const gcl_cuda_memcpy3d *c = (const gcl_cuda_memcpy3d *)pCopy;
    if (!c->WidthInBytes || !c->Height || !c->Depth) return CUDA_SUCCESS;
    gcl_rs_memcpy3d_plan p3d;
    if (!gcl_cuda_rs_plan_memcpy3d(c->WidthInBytes, c->Height, c->Depth,
                                   c->srcPitch, c->srcHeight,
                                   c->dstPitch, c->dstHeight, &p3d))
        return CUDA_ERROR_INVALID_VALUE;
    size_t sp = p3d.src_pitch;
    size_t sh = c->srcHeight ? c->srcHeight : c->Height;
    size_t dp = p3d.dst_pitch;
    size_t dh = c->dstHeight ? c->dstHeight : c->Height;
    struct {
        size_t srcXInBytes, srcY;
        int srcMemoryType;
        const void *srcHost;
        CUdeviceptr srcDevice;
        void *srcArray;
        size_t srcPitch;
        size_t dstXInBytes, dstY;
        int dstMemoryType;
        void *dstHost;
        CUdeviceptr dstDevice;
        void *dstArray;
        size_t dstPitch;
        size_t WidthInBytes, Height;
    } m2d;
    m2d.srcXInBytes = c->srcXInBytes;
    m2d.srcMemoryType = c->srcMemoryType;
    m2d.srcHost = c->srcHost;
    m2d.srcDevice = c->srcDevice;
    m2d.srcArray = c->srcArray;
    m2d.srcPitch = sp;
    m2d.dstXInBytes = c->dstXInBytes;
    m2d.dstMemoryType = c->dstMemoryType;
    m2d.dstHost = c->dstHost;
    m2d.dstDevice = c->dstDevice;
    m2d.dstArray = c->dstArray;
    m2d.dstPitch = dp;
    m2d.WidthInBytes = c->WidthInBytes;
    m2d.Height = c->Height;
    for (size_t z = 0; z < c->Depth; z++) {
        m2d.srcY = c->srcY + (c->srcZ + z) * sh;
        m2d.dstY = c->dstY + (c->dstZ + z) * dh;
        CUresult r = cuMemcpy2D_v2(&m2d);
        if (r != CUDA_SUCCESS) return r;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemcpy3D(const void *pCopy) {
    return cuMemcpy3D_v2(pCopy);
}
static CUresult gcl_apply_memcpy3d_to_aux(gcl_graph_aux *a, const void *pCopy, int snapshot_h2d);
DLLEXPORT CUresult cuMemcpy3DAsync_v2(const void *pCopy, CUstream hStream) {
    if (gcl_is_capturing(hStream)) {
        if (!pCopy) return CUDA_ERROR_INVALID_VALUE;
        const gcl_cuda_memcpy3d *c = (const gcl_cuda_memcpy3d *)pCopy;
        if (!c->WidthInBytes || !c->Height || !c->Depth) return CUDA_SUCCESS;
        if (!g_cap_graph || c->Depth > (size_t)(GCL_MAX_GRAPH_NODES - g_cap_graph->count)) return CUDA_ERROR_OUT_OF_MEMORY;
        uint32_t start_count = g_cap_graph->count;
        int prev_dev = g_cap_graph->dev;
        uint8_t si = gcl_cap_track_stream(hStream);
        int32_t prev_last = g_cap_stream_last[si];
        int32_t prev_xdep = g_cap_stream_xdep[si];
        size_t sp = c->srcPitch ? c->srcPitch : c->WidthInBytes;
        size_t sh = c->srcHeight ? c->srcHeight : c->Height;
        size_t dp = c->dstPitch ? c->dstPitch : c->WidthInBytes;
        size_t dh = c->dstHeight ? c->dstHeight : c->Height;
        for (size_t z = 0; z < c->Depth; z++) {
            gcl_cuda_memcpy3d sl = *c;
            sl.Depth = 1;
            sl.srcZ = 0;
            sl.dstZ = 0;
            sl.srcY = c->srcY + (c->srcZ + z) * sh;
            sl.dstY = c->dstY + (c->dstZ + z) * dh;
            sl.srcPitch = sp;
            sl.dstPitch = dp;
            uint32_t idx = g_cap_graph->count;
            gcl_graph_aux tmp_a;
            CUresult ar = gcl_apply_memcpy3d_to_aux(&tmp_a, &sl, 1);
            if (ar != CUDA_SUCCESS) {
                for (uint32_t k = start_count; k < g_cap_graph->count; k++) {
                    gcl_aux_free_owned(&g_cap_graph->aux[k]);
                    memset(&g_cap_graph->aux[k], 0, sizeof(g_cap_graph->aux[k]));
                    if (g_cap_graph->meta) memset(&g_cap_graph->meta->refs[k], 0, sizeof(g_cap_graph->meta->refs[k]));
                }
                while (g_cap_graph->edge_count &&
                       (g_cap_graph->edges[g_cap_graph->edge_count - 1] >> 16) >= start_count)
                    --g_cap_graph->edge_count;
                g_cap_graph->count = start_count;
                g_cap_graph->dev = prev_dev;
                g_cap_stream_last[si] = prev_last;
                g_cap_stream_xdep[si] = prev_xdep;
                return ar;
            }
            g_cap_graph->count++;
            g_cap_graph->dev = g_cur_dev;
            g_cap_graph->aux[idx] = tmp_a;
            gcl_graph_aux *a = &g_cap_graph->aux[idx];
            if (a->kind == 3 || a->kind == 1 || (a->kind == 14 && ((a->uc >> 4) & 0xFU) == 2)) {
                size_t d_span = (a->kind == 14 && a->h) ? ((size_t)(a->h - 1U) * a->dp + a->w) : a->len;
                watch_va_xfer("3DA", a->dst, (a->kind == 3 || (a->kind == 14 && (a->uc & 0xFU) == 1)) ? (const void *)(uintptr_t)a->src : NULL, d_span);
            }
            gcl_cap_record_stream_node(idx, hStream);
            if (g_cap_graph->meta) {
                g_cap_graph->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g_cap_graph };
            }
        }
        return CUDA_SUCCESS;
    }
    return cuMemcpy3D_v2(pCopy);
}
DLLEXPORT CUresult cuMemcpy3DAsync(const void *pCopy, CUstream hStream) {
    return cuMemcpy3DAsync_v2(pCopy, hStream);
}

/* ===== P1: Context / Device Graph Mem & Graph API Extensions ===== */
DLLEXPORT CUresult cuCtxGetId(CUcontext ctx, unsigned long long *ctxId) {
    if (!ctxId) return CUDA_ERROR_INVALID_VALUE;
    *ctxId = (unsigned long long)(ctx_to_dev(ctx) + 1);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxRecordEvent(CUcontext hCtx, CUevent hEvent) {
    (void)hCtx;
    return cuEventRecord(hEvent, NULL);
}
DLLEXPORT CUresult cuCtxWaitEvent(CUcontext hCtx, CUevent hEvent) {
    (void)hCtx;
    return cuStreamWaitEvent(NULL, hEvent, 0);
}
DLLEXPORT CUresult cuDeviceGetGraphMemAttribute(CUdevice device, int attr, void *value) {
    (void)attr;
    if (!value || device < 0 || device >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    *(uint64_t *)value = 0ULL;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceSetGraphMemAttribute(CUdevice device, int attr, void *value) {
    (void)attr;
    if (!value || device < 0 || device >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGraphMemTrim(CUdevice device) {
    if (device < 0 || device >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    return CUDA_SUCCESS;
}

static CUresult gcl_edit_edges(gcl_graph *g, const CUgraphNode *from, const CUgraphNode *to,
                                const void *data, size_t n, int remove_edges) {
    if (!g || !g->meta || (n && (!from || !to))) return CUDA_ERROR_INVALID_VALUE;
    if (!n) return CUDA_SUCCESS;
    CUresult r = gcl_edge_data(data, n);
    if (r != CUDA_SUCCESS) return r;
    if (remove_edges && n > g->edge_count) return CUDA_ERROR_INVALID_VALUE;
    if (!remove_edges && g->edge_count + n + 2 * (GCL_MAX_GRAPH_NODES - g->count) > GCL_EDGE_LIMIT)
        return CUDA_ERROR_OUT_OF_MEMORY;
    /* Prepare the entire edit before committing, including duplicate checks. */
    uint32_t *delta = (uint32_t *)malloc(n * sizeof(*delta));
    if (!delta) return CUDA_ERROR_OUT_OF_MEMORY;
    for (size_t i = 0; i < n; ++i) {
        int a = gcl_edge_ref(g, from[i]), b = gcl_edge_ref(g, to[i]);
        if (a < 0 || b < 0 || a == b) { free(delta); return CUDA_ERROR_INVALID_VALUE; }
        if (a > b) { free(delta); return CUDA_ERROR_NOT_SUPPORTED; }
        delta[i] = ((uint32_t)b << 16) | (uint32_t)a;
    }
    int32_t edit_ok = remove_edges
        ? gcl_cuda_rs_graph_edge_remove_sorted(g->edges, GCL_EDGE_LIMIT, &g->edge_count, delta, n)
        : gcl_cuda_rs_graph_edge_add_sorted(g->edges, GCL_EDGE_LIMIT, &g->edge_count, delta, n);
    if (!edit_ok) {
        free(delta);
        return CUDA_ERROR_INVALID_VALUE;
    }
    free(delta);
    g->explicit_order = 1;
    return CUDA_SUCCESS;
}
static CUresult gcl_list_edges(gcl_graph *g, CUgraphNode *from, CUgraphNode *to, void *data, size_t *n) {
    if (!g || !g->meta || !n || (!!from != !!to)) return CUDA_ERROR_INVALID_VALUE;
    if (!from) { *n = g->edge_count; return CUDA_SUCCESS; }
    if (*n > SIZE_MAX / 8) return CUDA_ERROR_INVALID_VALUE;
    if (data) memset(data, 0, *n * 8);
    for (size_t i = 0; i < *n; ++i) {
        from[i] = i < g->edge_count ? (CUgraphNode)&g->meta->refs[g->edges[i] & 65535U] : NULL;
        to[i] = i < g->edge_count ? (CUgraphNode)&g->meta->refs[g->edges[i] >> 16] : NULL;
    }
    if (*n > g->edge_count) *n = g->edge_count;
    return CUDA_SUCCESS;
}
static CUresult gcl_neighbors(CUgraphNode h, CUgraphNode *out, void *data, size_t *n, int outgoing) {
    if (!h || !n) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)((gcl_gnode_ref *)h)->graph;
    int index = gcl_edge_ref(g, h);
    if (index < 0) return CUDA_ERROR_INVALID_VALUE;
    size_t cap = out ? *n : 0, count = 0;
    if (cap > SIZE_MAX / 8) return CUDA_ERROR_INVALID_VALUE;
    if (data && cap) memset(data, 0, cap * 8);
    for (uint32_t i = 0; i < g->edge_count; ++i) {
        uint32_t src = g->edges[i] & 65535U, dst = g->edges[i] >> 16;
        if ((outgoing ? src : dst) != (uint32_t)index) continue;
        if (count < cap) out[count] = (CUgraphNode)&g->meta->refs[outgoing ? dst : src];
        ++count;
    }
    for (size_t i = count; i < cap; ++i) out[i] = NULL;
    *n = (!out || count < cap) ? count : cap;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphAddDependencies(CUgraph hGraph, const CUgraphNode *from, const CUgraphNode *to, size_t numDependencies) {
    return gcl_edit_edges((gcl_graph *)hGraph, from, to, NULL, numDependencies, 0);
}
DLLEXPORT CUresult cuGraphAddDependencies_v2(CUgraph hGraph, const CUgraphNode *from, const CUgraphNode *to, const void *edgeData, size_t numDependencies) {
    return gcl_edit_edges((gcl_graph *)hGraph, from, to, edgeData, numDependencies, 0);
}
DLLEXPORT CUresult cuGraphRemoveDependencies(CUgraph hGraph, const CUgraphNode *from, const CUgraphNode *to, size_t numDependencies) {
    return gcl_edit_edges((gcl_graph *)hGraph, from, to, NULL, numDependencies, 1);
}
DLLEXPORT CUresult cuGraphRemoveDependencies_v2(CUgraph hGraph, const CUgraphNode *from, const CUgraphNode *to, const void *edgeData, size_t numDependencies) {
    return gcl_edit_edges((gcl_graph *)hGraph, from, to, edgeData, numDependencies, 1);
}
DLLEXPORT CUresult cuGraphGetEdges(CUgraph hGraph, CUgraphNode *from, CUgraphNode *to, size_t *numEdges) {
    return gcl_list_edges((gcl_graph *)hGraph, from, to, NULL, numEdges);
}
DLLEXPORT CUresult cuGraphGetEdges_v2(CUgraph hGraph, CUgraphNode *from, CUgraphNode *to, void *edgeData, size_t *numEdges) {
    return gcl_list_edges((gcl_graph *)hGraph, from, to, edgeData, numEdges);
}
DLLEXPORT CUresult cuGraphGetRootNodes(CUgraph hGraph, CUgraphNode *rootNodes, size_t *numRootNodes) {
    if (!hGraph || !numRootNodes) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraph;
    size_t cap = rootNodes ? *numRootNodes : 0, count = 0;
    uint8_t child[GCL_MAX_GRAPH_NODES] = {0};
    for (uint32_t i = 0; i < g->edge_count; ++i) child[g->edges[i] >> 16] = 1;
    for (uint32_t i = 0; i < g->count; ++i) if (!child[i]) {
        if (count < cap) rootNodes[count] = (CUgraphNode)&g->meta->refs[i];
        ++count;
    }
    for (size_t i = count; i < cap; ++i) rootNodes[i] = NULL;
    *numRootNodes = (!rootNodes || count < cap) ? count : cap;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphNodeGetDependencies(CUgraphNode hNode, CUgraphNode *dependencies, size_t *numDependencies) {
    return gcl_neighbors(hNode, dependencies, NULL, numDependencies, 0);
}
DLLEXPORT CUresult cuGraphNodeGetDependencies_v2(CUgraphNode hNode, CUgraphNode *dependencies, void *edgeData, size_t *numDependencies) {
    return gcl_neighbors(hNode, dependencies, edgeData, numDependencies, 0);
}
DLLEXPORT CUresult cuGraphNodeGetDependentNodes(CUgraphNode hNode, CUgraphNode *dependentNodes, size_t *numDependentNodes) {
    return gcl_neighbors(hNode, dependentNodes, NULL, numDependentNodes, 1);
}
DLLEXPORT CUresult cuGraphNodeGetDependentNodes_v2(CUgraphNode hNode, CUgraphNode *dependentNodes, void *edgeData, size_t *numDependentNodes) {
    return gcl_neighbors(hNode, dependentNodes, edgeData, numDependentNodes, 1);
}
DLLEXPORT CUresult cuGraphUpload(CUgraphExec hGraphExec, CUstream hStream) {
    (void)hStream;
    return hGraphExec ? CUDA_SUCCESS : CUDA_ERROR_INVALID_VALUE;
}
DLLEXPORT CUresult cuGraphInstantiateWithParams(CUgraphExec *phGraphExec, CUgraph hGraph, void *instantiateParams) {
    unsigned long long flags = instantiateParams ? *(const unsigned long long *)instantiateParams : 0ULL;
    return cuGraphInstantiate(phGraphExec, hGraph, flags);
}
DLLEXPORT CUresult cuGraphExecGetFlags(CUgraphExec hGraphExec, unsigned long long *flags) {
    if (!hGraphExec || !flags) return CUDA_ERROR_INVALID_VALUE;
    *flags = 0ULL;
    return CUDA_SUCCESS;
}
static int gcl_switchable_node(gcl_graph *ex, gcl_gnode_ref *ref) {
    if (!ex || !ref || ref->magic != GCL_GNODE_MAGIC || !ex->meta ||
        ref->idx >= ex->count || &ex->meta->refs[ref->idx] != ref) return 0;
    const gcl_graph_aux *a = &ex->aux[ref->idx];
    uint8_t kind = a->orig_kind ? a->orig_kind : a->kind;
    return kind <= 4 || kind == 7 || kind == 8 || kind == 14 || kind == 15 || kind == 17;
}
DLLEXPORT CUresult cuGraphNodeSetEnabled(CUgraphExec hGraphExec, CUgraphNode hNode, unsigned int isEnabled) {
    gcl_graph *ex = (gcl_graph *)hGraphExec;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    if (isEnabled > 1 || !gcl_switchable_node(ex, ref)) return CUDA_ERROR_INVALID_VALUE;
    if (ex->disabled[ref->idx] != !isEnabled) {
        if (gcl_exec_invalidate_seg(ex, ref->idx)) return CUDA_ERROR_UNKNOWN;
        ex->disabled[ref->idx] = (uint8_t)!isEnabled;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphNodeGetEnabled(CUgraphExec hGraphExec, CUgraphNode hNode, unsigned int *isEnabled) {
    gcl_graph *ex = (gcl_graph *)hGraphExec;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    if (!isEnabled || !gcl_switchable_node(ex, ref)) return CUDA_ERROR_INVALID_VALUE;
    *isEnabled = !ex->disabled[ref->idx];
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphDestroyNode(CUgraphNode hNode) {
    (void)hNode;
    return CUDA_SUCCESS;
}
static CUresult gcl_apply_memcpy3d_to_aux(gcl_graph_aux *a, const void *pCopy, int snapshot_h2d);
DLLEXPORT CUresult cuGraphAddMemcpyNode(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps, const void *copyParams, CUcontext ctx) {
    CUresult edge_rc = gcl_check_parents((gcl_graph *)hGraph, deps, ndeps);
    if (edge_rc != CUDA_SUCCESS) return edge_rc; (void)ctx;
    if (!hGraph || !copyParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (g->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    if (!g->meta) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph_aux tmp_a;
    CUresult ar = gcl_apply_memcpy3d_to_aux(&tmp_a, copyParams, 1);
    if (ar != CUDA_SUCCESS) return ar;
    uint32_t idx = g->count++;
    g->aux[idx] = tmp_a;
    gcl_graph_aux *a = &g->aux[idx];
    if ((a->kind == 1 || a->kind == 3 || (a->kind == 14 && ((a->uc >> 4) & 0xFU) == 2))) {
        gcl_drv_buf *bd = find_buf_cur_first(a->dst, &(uint64_t){0});
        if (bd) g->dev = bd->dev;
    } else if (a->kind == 2 || (a->kind == 14 && (a->uc & 0xFU) == 2)) {
        gcl_drv_buf *bs = find_buf_cur_first(a->src, &(uint64_t){0});
        if (bs) g->dev = bs->dev;
    }
    g->node_seg_start[idx] = 0xFFFFFFFFU;
    gcl_record_parents(g, idx, deps, ndeps);
    g->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g };
    if (phGraphNode) *phGraphNode = (CUgraphNode)&g->meta->refs[idx];
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphAddMemsetNode(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps, const void *memsetParams, CUcontext ctx) {
    CUresult edge_rc = gcl_check_parents((gcl_graph *)hGraph, deps, ndeps);
    if (edge_rc != CUDA_SUCCESS) return edge_rc; (void)ctx;
    if (!hGraph || !memsetParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (g->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    const struct {
        CUdeviceptr dst;
        size_t pitch;
        unsigned int value;
        unsigned int elementSize;
        size_t width;
        size_t height;
    } *m = memsetParams;
    uint8_t kind = (m->elementSize == 4) ? 8 : (m->elementSize == 2) ? 7 : 4;
    size_t h = m->height ? m->height : 1;
    size_t len = m->width * h;
    uint32_t idx = g->count++;
    gcl_graph_aux *a = &g->aux[idx];
    memset(a, 0, sizeof(*a));
    a->kind = kind; a->uc = (uint8_t)m->value; a->val32 = m->value; a->dst = (uint64_t)m->dst; a->src = 0; a->len = len;
    a->sp = (uint32_t)m->pitch; a->dp = (uint32_t)m->pitch; a->w = (uint32_t)m->width; a->h = (uint32_t)h;
    g->node_seg_start[idx] = 0xFFFFFFFFU;
    gcl_record_parents(g, idx, deps, ndeps);
    g->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g };
    if (phGraphNode) *phGraphNode = (CUgraphNode)&g->meta->refs[idx];
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphAddEventRecordNode(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps, CUevent event) {
    CUresult edge_rc = gcl_check_parents((gcl_graph *)hGraph, deps, ndeps);
    if (edge_rc != CUDA_SUCCESS) return edge_rc;
    if (!hGraph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (g->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    uint32_t idx = g->count++;
    gcl_graph_aux *a = &g->aux[idx];
    a->kind = 9; a->uc = 0; a->val32 = 0U; a->dst = (uint64_t)(uintptr_t)event; a->src = 0; a->len = 0;
    g->node_seg_start[idx] = 0xFFFFFFFFU;
    gcl_record_parents(g, idx, deps, ndeps);
    g->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g };
    if (phGraphNode) *phGraphNode = (CUgraphNode)&g->meta->refs[idx];
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphAddEventWaitNode(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps, CUevent event) {
    CUresult edge_rc = gcl_check_parents((gcl_graph *)hGraph, deps, ndeps);
    if (edge_rc != CUDA_SUCCESS) return edge_rc;
    if (!hGraph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (g->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    uint32_t idx = g->count++;
    gcl_graph_aux *a = &g->aux[idx];
    a->kind = 10; a->uc = 0; a->val32 = 0U; a->dst = (uint64_t)(uintptr_t)event; a->src = 0; a->len = 0;
    g->node_seg_start[idx] = 0xFFFFFFFFU;
    gcl_record_parents(g, idx, deps, ndeps);
    g->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g };
    if (phGraphNode) *phGraphNode = (CUgraphNode)&g->meta->refs[idx];
    return CUDA_SUCCESS;
}

/* ===== CUDA 12.8 / 13.0 Graph Node, Clone, Capture, Memory Advice, Batch Copy, Texture/Array APIs ===== */
DLLEXPORT CUresult cuGraphAddKernelNode_v2(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps, const void *nodeParams) {
    CUresult edge_rc = gcl_check_parents((gcl_graph *)hGraph, deps, ndeps);
    if (edge_rc != CUDA_SUCCESS) { NLOG("[cond] k2 check_parents rc=%d g=%p ndeps=%zu\n", (int)edge_rc, hGraph, ndeps); return edge_rc; }
    if (!hGraph || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (g->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    uint32_t idx = g->count++;
    g->aux[idx].kind = 0;
    g->node_seg_start[idx] = 0xFFFFFFFFU;
    CUresult r = gcl_apply_kernel_node_params(g, idx, nodeParams, 1);
    if (r != CUDA_SUCCESS) { g->count--; return r; }
    gcl_record_parents(g, idx, deps, ndeps);
    g->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g };
    if (phGraphNode) *phGraphNode = (CUgraphNode)&g->meta->refs[idx];
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphClone(CUgraph *phGraphClone, CUgraph originalGraph) {
    if (!phGraphClone || !originalGraph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *src = (gcl_graph *)originalGraph;
    gcl_graph *dst = gcl_graph_storage(src, 0);
    if (!dst) return CUDA_ERROR_OUT_OF_MEMORY;
    for (uint32_t i = 0; i < dst->count; i++) {
        if (gcl_aux_dup_src(&dst->aux[i], &src->aux[i]) != 0) {
            for (uint32_t j = 0; j < i; j++) gcl_aux_free_owned(&dst->aux[j]);
            free(dst);
            return CUDA_ERROR_OUT_OF_MEMORY;
        }
    }
    memset(dst->seg_handle, 0, sizeof(dst->seg_handle));
    memset(dst->seg_len, 0, sizeof(dst->seg_len));
    memset(dst->seg_dirty, 0, sizeof(dst->seg_dirty));
    memset(dst->seg_start_qmd_va, 0, sizeof(dst->seg_start_qmd_va));
    memset(dst->seg_dag_push_va, 0, sizeof(dst->seg_dag_push_va));
    memset(dst->seg_dag_push_words, 0, sizeof(dst->seg_dag_push_words));
    memset(dst->node_seg_start, 0xFF, sizeof(dst->node_seg_start));
    dst->meta = (gcl_graph_meta *)calloc(1, sizeof(*dst->meta));
    if (!dst->meta) { gcl_graph_free_aux_owned(dst); free(dst); return CUDA_ERROR_OUT_OF_MEMORY; }
    dst->meta->refcnt = 1;
    for (uint32_t i = 0; i < dst->count; i++) {
        dst->meta->refs[i] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, i, dst };
    }
    *phGraphClone = (CUgraph)dst;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphNodeFindInClone(CUgraphNode *phNode, CUgraphNode hOriginalNode, CUgraph hClonedGraph) {
    if (!phNode || !hOriginalNode || !hClonedGraph) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hOriginalNode;
    gcl_graph *cl = (gcl_graph *)hClonedGraph;
    if (ref->magic != GCL_GNODE_MAGIC || ref->idx >= cl->count || !cl->meta) return CUDA_ERROR_INVALID_VALUE;
    *phNode = (CUgraphNode)&cl->meta->refs[ref->idx];
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphAddChildGraphNode(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps, CUgraph childGraph) {
    CUresult edge_rc = gcl_check_parents((gcl_graph *)hGraph, deps, ndeps);
    if (edge_rc != CUDA_SUCCESS) return edge_rc;
    if (!hGraph || !childGraph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (g->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    CUgraph cloned = NULL;
    CUresult cr = cuGraphClone(&cloned, childGraph);
    if (cr != CUDA_SUCCESS) return cr;
    uint32_t idx = g->count++;
    gcl_graph_aux *a = &g->aux[idx];
    a->kind = 11; a->uc = 0; a->val32 = 0U; a->dst = (uint64_t)(uintptr_t)cloned; a->src = 0; a->len = 0;
    g->node_seg_start[idx] = 0xFFFFFFFFU;
    gcl_record_parents(g, idx, deps, ndeps);
    g->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g };
    if (phGraphNode) *phGraphNode = (CUgraphNode)&g->meta->refs[idx];
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphChildGraphNodeGetGraph(CUgraphNode hNode, CUgraph *phGraph) {
    if (!hNode || !phGraph) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    if (ref->magic != GCL_GNODE_MAGIC || !ref->graph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)ref->graph;
    if (ref->idx >= g->count || g->aux[ref->idx].kind != 11) return CUDA_ERROR_INVALID_VALUE;
    *phGraph = (CUgraph)(uintptr_t)g->aux[ref->idx].dst;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphExecChildGraphNodeSetParams(CUgraphExec hGraphExec, CUgraphNode hNode, CUgraph childGraph) {
    if (!hGraphExec || !hNode || !childGraph) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    gcl_graph *ex = (gcl_graph *)hGraphExec;
    if (ref->magic != GCL_GNODE_MAGIC || ref->idx >= ex->count || ex->aux[ref->idx].kind != 11) return CUDA_ERROR_INVALID_VALUE;
    CUgraph cloned = NULL;
    CUresult cr = cuGraphClone(&cloned, childGraph);
    if (cr != CUDA_SUCCESS) return cr;
    if (ex->aux[ref->idx].src) {
        cuGraphExecDestroy((CUgraphExec)(uintptr_t)ex->aux[ref->idx].src);
        ex->aux[ref->idx].src = 0ULL;
        ex->aux[ref->idx].flags &= (uint8_t)~GCL_AUX_FLAG_OWNED_SRC;
    }
    if (ex->aux[ref->idx].dst) cuGraphDestroy((CUgraph)(uintptr_t)ex->aux[ref->idx].dst);
    ex->aux[ref->idx].dst = (uint64_t)(uintptr_t)cloned;
    return CUDA_SUCCESS;
}
static void gcl_fill_memcpy3d_from_aux(const gcl_graph_aux *a, void *out) {
    struct {
        size_t srcXInBytes, srcY, srcZ, srcLOD; int srcMemoryType; const void *srcHost; CUdeviceptr srcDevice; void *srcArray; void *reserved0; size_t srcPitch, srcHeight;
        size_t dstXInBytes, dstY, dstZ, dstLOD; int dstMemoryType; void *dstHost; CUdeviceptr dstDevice; void *dstArray; void *reserved1; size_t dstPitch, dstHeight;
        size_t WidthInBytes, Height, Depth;
    } *c = out;
    memset(c, 0, sizeof(*c));
    c->WidthInBytes = a->len; c->Height = 1; c->Depth = 1;
    if (a->kind == 14) {
        int st = (int)(a->uc & 0xFU), dt = (int)((a->uc >> 4) & 0xFU);
        c->srcMemoryType = st; c->dstMemoryType = dt;
        if (st == 1) c->srcHost = (const void *)(uintptr_t)a->src; else c->srcDevice = (CUdeviceptr)a->src;
        if (dt == 1) c->dstHost = (void *)(uintptr_t)a->dst; else c->dstDevice = (CUdeviceptr)a->dst;
        c->srcPitch = a->sp; c->dstPitch = a->dp; c->WidthInBytes = a->w; c->Height = a->h; c->Depth = 1;
    } else if (a->kind == 1 || a->kind == 15) { c->srcMemoryType = 2; c->srcDevice = (CUdeviceptr)a->src; c->dstMemoryType = 2; c->dstDevice = (CUdeviceptr)a->dst; }
    else if (a->kind == 2) { c->srcMemoryType = 2; c->srcDevice = (CUdeviceptr)a->src; c->dstMemoryType = 1; c->dstHost = (void *)(uintptr_t)a->dst; }
    else if (a->kind == 3) { c->srcMemoryType = 1; c->srcHost = (const void *)(uintptr_t)a->src; c->dstMemoryType = 2; c->dstDevice = (CUdeviceptr)a->dst; }
}
static CUresult gcl_apply_memcpy3d_to_aux(gcl_graph_aux *a, const void *pCopy, int snapshot_h2d) {
    const gcl_cuda_memcpy3d *c = (const gcl_cuda_memcpy3d *)pCopy;
    size_t sp = c->srcPitch ? c->srcPitch : c->WidthInBytes;
    size_t sh = c->srcHeight ? c->srcHeight : (c->Height ? c->Height : 1);
    size_t dp = c->dstPitch ? c->dstPitch : c->WidthInBytes;
    size_t dh = c->dstHeight ? c->dstHeight : (c->Height ? c->Height : 1);
    size_t h = c->Height ? c->Height : 1;
    size_t d = c->Depth ? c->Depth : 1;
    int st = c->srcMemoryType, dt = c->dstMemoryType;
    const void *s_raw_host = c->srcHost;
    void *d_raw_host = c->dstHost;
    if (d > 1) return CUDA_ERROR_NOT_SUPPORTED;
    if (st == 4) {
        if (find_buf_cur_first(c->srcDevice, &(uint64_t){0})) st = 2;
        else { st = 1; s_raw_host = (const void *)(uintptr_t)c->srcDevice; }
    }
    if (dt == 4) {
        if (find_buf_cur_first(c->dstDevice, &(uint64_t){0})) dt = 2;
        else { dt = 1; d_raw_host = (void *)(uintptr_t)c->dstDevice; }
    }
    if ((st != 1 && st != 2) || (dt != 1 && dt != 2) || (st == 1 && dt == 1)) {
        return CUDA_ERROR_NOT_SUPPORTED;
    }
    size_t s_row = c->srcY + c->srcZ * sh;
    size_t d_row = c->dstY + c->dstZ * dh;
    uint64_t src = (st == 1) ? (uint64_t)(uintptr_t)((const uint8_t *)s_raw_host + s_row * sp + c->srcXInBytes)
                             : (uint64_t)(c->srcDevice + s_row * sp + c->srcXInBytes);
    uint64_t dst = (dt == 1) ? (uint64_t)(uintptr_t)((uint8_t *)d_raw_host + d_row * dp + c->dstXInBytes)
                             : (uint64_t)(c->dstDevice + d_row * dp + c->dstXInBytes);
    memset(a, 0, sizeof(*a));
    a->len = c->WidthInBytes * h;
    if (h > 1 && (sp != c->WidthInBytes || dp != c->WidthInBytes)) {
        a->kind = 14;
        a->uc = (uint8_t)((st & 0xFU) | ((dt & 0xFU) << 4));
        a->src = src; a->dst = dst;
        a->sp = (uint32_t)sp; a->dp = (uint32_t)dp; a->w = (uint32_t)c->WidthInBytes; a->h = (uint32_t)h;
        if (snapshot_h2d && st == 1 && dt == 2 && a->src && a->len > 0 && a->len <= (64ULL * 1024ULL * 1024ULL) &&
                !gcl_graph_pinned_src(a->src, a->sp, a->w, a->h, g_cur_dev)) {
            uint8_t *snap = (uint8_t *)malloc(a->len);
            if (!snap) return CUDA_ERROR_OUT_OF_MEMORY;
            for (uint32_t y = 0; y < a->h; y++) {
                memcpy(snap + (size_t)y * a->w, (const uint8_t *)(uintptr_t)a->src + (size_t)y * a->sp, a->w);
            }
            a->src = (uint64_t)(uintptr_t)snap;
            a->sp = a->w;
            a->flags |= GCL_AUX_FLAG_OWNED_SRC;
        }
    } else if (st == 2 && dt == 2) {
        uint64_t so = 0, doff = 0;
        gcl_drv_buf *bs = find_buf_cur_first((CUdeviceptr)src, &so);
        gcl_drv_buf *bd = find_buf_cur_first((CUdeviceptr)dst, &doff);
        if (bs && bd && bs->dev != bd->dev) {
            a->kind = 15; a->src = src; a->dst = dst;
            a->sp = (uint32_t)bs->dev; a->dp = (uint32_t)bd->dev;
        } else {
            a->kind = 1; a->src = src; a->dst = dst;
        }
    }
    else if (st == 2 && dt == 1) { a->kind = 2; a->src = src; a->dst = dst; }
    else {
        a->kind = 3; a->src = src; a->dst = dst;
        if (snapshot_h2d && a->src && a->len > 0 && a->len <= (64ULL * 1024ULL * 1024ULL) &&
                !gcl_graph_pinned_src(a->src, a->len, a->len, 1, g_cur_dev)) {
            void *snap = malloc(a->len);
            if (!snap) return CUDA_ERROR_OUT_OF_MEMORY;
            memcpy(snap, (const void *)(uintptr_t)a->src, a->len);
            a->src = (uint64_t)(uintptr_t)snap;
            a->flags |= GCL_AUX_FLAG_OWNED_SRC;
        }
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphMemcpyNodeGetParams(CUgraphNode hNode, void *nodeParams) {
    if (!hNode || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    if (ref->magic != GCL_GNODE_MAGIC || !ref->graph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)ref->graph;
    if (ref->idx >= g->count) return CUDA_ERROR_INVALID_VALUE;
    if (g->aux[ref->idx].kind == 17) {
        gcl_cuda_memcpy3d desc;
        memcpy(&desc, (const void *)(uintptr_t)g->aux[ref->idx].src, sizeof(desc));
        desc.reserved0 = desc.reserved1 = NULL;
        memcpy(nodeParams, &desc, sizeof(desc));
        return CUDA_SUCCESS;
    }
    gcl_fill_memcpy3d_from_aux(&g->aux[ref->idx], nodeParams);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphMemcpyNodeSetParams(CUgraphNode hNode, const void *nodeParams) {
    if (!hNode || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    if (ref->magic != GCL_GNODE_MAGIC || !ref->graph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)ref->graph;
    if (ref->idx >= g->count) return CUDA_ERROR_INVALID_VALUE;
    if (g->aux[ref->idx].kind == 15 || g->aux[ref->idx].kind == 17) return CUDA_ERROR_NOT_SUPPORTED;
    gcl_graph_aux tmp_a;
    CUresult ar = gcl_apply_memcpy3d_to_aux(&tmp_a, nodeParams, 1);
    if (ar != CUDA_SUCCESS) return ar;
    gcl_aux_free_owned(&g->aux[ref->idx]);
    g->aux[ref->idx] = tmp_a;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphExecMemcpyNodeSetParams(CUgraphExec hGraphExec, CUgraphNode hNode, const void *copyParams, CUcontext ctx) {
    (void)ctx;
    if (!hGraphExec || !hNode || !copyParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    gcl_graph *ex = (gcl_graph *)hGraphExec;
    if (ref->magic != GCL_GNODE_MAGIC || !ex->meta || ref->idx >= ex->count || &ex->meta->refs[ref->idx] != ref)
        return CUDA_ERROR_INVALID_VALUE;
    {
        uint8_t k = ex->aux[ref->idx].orig_kind ? ex->aux[ref->idx].orig_kind : ex->aux[ref->idx].kind;
        if (k != 1 && k != 2 && k != 3 && k != 14 && k != 15) return CUDA_ERROR_INVALID_VALUE;
    }
    gcl_graph_aux tmp_a;
    CUresult ar = gcl_apply_memcpy3d_to_aux(&tmp_a, copyParams, 1);
    if (ar != CUDA_SUCCESS) return ar;
    if (gcl_exec_invalidate_seg(ex, ref->idx)) { gcl_aux_free_owned(&tmp_a); return CUDA_ERROR_UNKNOWN; }
    gcl_aux_free_owned(&ex->aux[ref->idx]);
    ex->aux[ref->idx] = tmp_a;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphMemsetNodeGetParams(CUgraphNode hNode, void *nodeParams) {
    if (!hNode || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    if (ref->magic != GCL_GNODE_MAGIC || !ref->graph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)ref->graph;
    if (ref->idx >= g->count) return CUDA_ERROR_INVALID_VALUE;
    struct { CUdeviceptr dst; size_t pitch; unsigned int value; unsigned int elementSize; size_t width; size_t height; } *m = nodeParams;
    const gcl_graph_aux *a = &g->aux[ref->idx];
    m->dst = (CUdeviceptr)a->dst;
    m->pitch = a->sp;
    m->width = a->w ? a->w : a->len;
    m->height = a->h ? a->h : 1;
    m->elementSize = (a->kind == 8) ? 4U : ((a->kind == 7) ? 2U : 1U);
    m->value = (a->kind == 4) ? (unsigned int)a->uc : a->val32;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphMemsetNodeSetParams(CUgraphNode hNode, const void *nodeParams) {
    if (!hNode || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    if (ref->magic != GCL_GNODE_MAGIC || !ref->graph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)ref->graph;
    if (ref->idx >= g->count) return CUDA_ERROR_INVALID_VALUE;
    const struct { CUdeviceptr dst; size_t pitch; unsigned int value; unsigned int elementSize; size_t width; size_t height; } *m = nodeParams;
    gcl_graph_aux *a = &g->aux[ref->idx];
    gcl_aux_free_owned(a);
    size_t h = m->height ? m->height : 1;
    memset(a, 0, sizeof(*a));
    a->dst = (uint64_t)m->dst;
    a->len = m->width * h;
    a->kind = (m->elementSize == 4U) ? 8 : ((m->elementSize == 2U) ? 7 : 4);
    a->uc = (uint8_t)m->value; a->val32 = m->value;
    a->sp = (uint32_t)m->pitch; a->dp = (uint32_t)m->pitch; a->w = (uint32_t)m->width; a->h = (uint32_t)h;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphExecMemsetNodeSetParams(CUgraphExec hGraphExec, CUgraphNode hNode, const void *memsetParams, CUcontext ctx) {
    (void)ctx;
    if (!hGraphExec || !hNode || !memsetParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    gcl_graph *ex = (gcl_graph *)hGraphExec;
    if (ref->magic != GCL_GNODE_MAGIC || !ex->meta || ref->idx >= ex->count || &ex->meta->refs[ref->idx] != ref)
        return CUDA_ERROR_INVALID_VALUE;
    {
        uint8_t k = ex->aux[ref->idx].orig_kind ? ex->aux[ref->idx].orig_kind : ex->aux[ref->idx].kind;
        if (k != 4 && k != 7 && k != 8) return CUDA_ERROR_INVALID_VALUE;
    }
    if (gcl_exec_invalidate_seg(ex, ref->idx)) return CUDA_ERROR_UNKNOWN;
    const struct { CUdeviceptr dst; size_t pitch; unsigned int value; unsigned int elementSize; size_t width; size_t height; } *m = memsetParams;
    gcl_graph_aux *a = &ex->aux[ref->idx];
    gcl_aux_free_owned(a);
    size_t h = m->height ? m->height : 1;
    memset(a, 0, sizeof(*a));
    a->dst = (uint64_t)m->dst;
    a->len = m->width * h;
    a->kind = (m->elementSize == 4U) ? 8 : ((m->elementSize == 2U) ? 7 : 4);
    a->uc = (uint8_t)m->value; a->val32 = m->value;
    a->sp = (uint32_t)m->pitch; a->dp = (uint32_t)m->pitch; a->w = (uint32_t)m->width; a->h = (uint32_t)h;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphHostNodeGetParams(CUgraphNode hNode, void *nodeParams) {
    if (!hNode || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    if (ref->magic != GCL_GNODE_MAGIC || !ref->graph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)ref->graph;
    if (ref->idx >= g->count) return CUDA_ERROR_INVALID_VALUE;
    struct { void *fn; void *userData; } *h = nodeParams;
    h->fn = (void *)(uintptr_t)g->aux[ref->idx].dst;
    h->userData = (void *)(uintptr_t)g->aux[ref->idx].src;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphHostNodeSetParams(CUgraphNode hNode, const void *nodeParams) {
    if (!hNode || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    if (ref->magic != GCL_GNODE_MAGIC || !ref->graph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)ref->graph;
    if (ref->idx >= g->count) return CUDA_ERROR_INVALID_VALUE;
    const struct { void *fn; void *userData; } *h = nodeParams;
    gcl_aux_free_owned(&g->aux[ref->idx]);
    g->aux[ref->idx].kind = 5; g->aux[ref->idx].uc = 0;
    g->aux[ref->idx].dst = (uint64_t)(uintptr_t)h->fn;
    g->aux[ref->idx].src = (uint64_t)(uintptr_t)h->userData;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphExecHostNodeSetParams(CUgraphExec hGraphExec, CUgraphNode hNode, const void *nodeParams) {
    if (!hGraphExec || !hNode || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    gcl_graph *ex = (gcl_graph *)hGraphExec;
    if (ref->magic != GCL_GNODE_MAGIC || !ex->meta || ref->idx >= ex->count || &ex->meta->refs[ref->idx] != ref)
        return CUDA_ERROR_INVALID_VALUE;
    {
        uint8_t k = ex->aux[ref->idx].orig_kind ? ex->aux[ref->idx].orig_kind : ex->aux[ref->idx].kind;
        if (k != 5) return CUDA_ERROR_INVALID_VALUE;
    }
    const struct { void *fn; void *userData; } *h = nodeParams;
    gcl_aux_free_owned(&ex->aux[ref->idx]);
    ex->aux[ref->idx].kind = 5; ex->aux[ref->idx].uc = 0;
    ex->aux[ref->idx].dst = (uint64_t)(uintptr_t)h->fn;
    ex->aux[ref->idx].src = (uint64_t)(uintptr_t)h->userData;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphEventRecordNodeGetEvent(CUgraphNode hNode, CUevent *event_out) {
    if (!hNode || !event_out) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    if (ref->magic != GCL_GNODE_MAGIC || !ref->graph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)ref->graph;
    if (ref->idx >= g->count) return CUDA_ERROR_INVALID_VALUE;
    *event_out = (CUevent)(uintptr_t)g->aux[ref->idx].dst;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphEventRecordNodeSetEvent(CUgraphNode hNode, CUevent event) {
    if (!hNode) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    if (ref->magic != GCL_GNODE_MAGIC || !ref->graph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)ref->graph;
    if (ref->idx >= g->count) return CUDA_ERROR_INVALID_VALUE;
    g->aux[ref->idx].dst = (uint64_t)(uintptr_t)event;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphExecEventRecordNodeSetEvent(CUgraphExec hGraphExec, CUgraphNode hNode, CUevent event) {
    if (!hGraphExec || !hNode) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    gcl_graph *ex = (gcl_graph *)hGraphExec;
    if (ref->magic != GCL_GNODE_MAGIC || !ex->meta || ref->idx >= ex->count || &ex->meta->refs[ref->idx] != ref)
        return CUDA_ERROR_INVALID_VALUE;
    {
        uint8_t k = ex->aux[ref->idx].orig_kind ? ex->aux[ref->idx].orig_kind : ex->aux[ref->idx].kind;
        if (k != 9 && k != 10) return CUDA_ERROR_INVALID_VALUE;
    }
    ex->aux[ref->idx].dst = (uint64_t)(uintptr_t)event;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphEventWaitNodeGetEvent(CUgraphNode hNode, CUevent *event_out) { return cuGraphEventRecordNodeGetEvent(hNode, event_out); }
DLLEXPORT CUresult cuGraphEventWaitNodeSetEvent(CUgraphNode hNode, CUevent event) { return cuGraphEventRecordNodeSetEvent(hNode, event); }
DLLEXPORT CUresult cuGraphExecEventWaitNodeSetEvent(CUgraphExec hGraphExec, CUgraphNode hNode, CUevent event) { return cuGraphExecEventRecordNodeSetEvent(hGraphExec, hNode, event); }

DLLEXPORT CUresult cuGraphAddMemAllocNode(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps, void *nodeParams) {
    CUresult edge_rc = gcl_check_parents((gcl_graph *)hGraph, deps, ndeps);
    if (edge_rc != CUDA_SUCCESS) return edge_rc;
    if (!hGraph || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    /* CUDA_MEM_ALLOC_NODE_PARAMS: +0x00 poolProps(64B), +0x40 accessDescs, +0x48 accessDescCount, +0x50 bytesize, +0x58 dptr */
    uint8_t *p = (uint8_t *)nodeParams;
    size_t sz = *(size_t *)(p + 0x50);
    CUdeviceptr dptr = 0;
    CUresult r = cuMemAlloc_v2(&dptr, sz ? sz : 256);
    if (r != CUDA_SUCCESS) return r;
    *(CUdeviceptr *)(p + 0x58) = dptr;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (g->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    uint32_t idx = g->count++;
    memset(&g->aux[idx], 0, sizeof(g->aux[idx]));
    g->aux[idx].kind = 12;
    g->aux[idx].dst = (uint64_t)dptr;
    g->aux[idx].len = sz;
    g->node_seg_start[idx] = 0xFFFFFFFFU;
    gcl_record_parents(g, idx, deps, ndeps);
    g->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g };
    if (phGraphNode) *phGraphNode = (CUgraphNode)&g->meta->refs[idx];
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphMemAllocNodeGetParams(CUgraphNode hNode, void *params_out) {
    if (!hNode || !params_out) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    if (ref->magic != GCL_GNODE_MAGIC || !ref->graph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)ref->graph;
    if (ref->idx >= g->count) return CUDA_ERROR_INVALID_VALUE;
    uint8_t *p = (uint8_t *)params_out;
    memset(p, 0, 0x60);
    *(size_t *)(p + 0x50) = g->aux[ref->idx].len;
    *(CUdeviceptr *)(p + 0x58) = (CUdeviceptr)g->aux[ref->idx].dst;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphAddMemFreeNode(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps, CUdeviceptr dptr) {
    CUresult edge_rc = gcl_check_parents((gcl_graph *)hGraph, deps, ndeps);
    if (edge_rc != CUDA_SUCCESS) return edge_rc;
    if (!hGraph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (g->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    uint32_t idx = g->count++;
    memset(&g->aux[idx], 0, sizeof(g->aux[idx]));
    g->aux[idx].kind = 13;
    g->aux[idx].dst = (uint64_t)dptr;
    g->node_seg_start[idx] = 0xFFFFFFFFU;
    gcl_record_parents(g, idx, deps, ndeps);
    g->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g };
    if (phGraphNode) *phGraphNode = (CUgraphNode)&g->meta->refs[idx];
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphMemFreeNodeGetParams(CUgraphNode hNode, CUdeviceptr *dptr_out) {
    if (!hNode || !dptr_out) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    if (ref->magic != GCL_GNODE_MAGIC || !ref->graph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)ref->graph;
    if (ref->idx >= g->count) return CUDA_ERROR_INVALID_VALUE;
    *dptr_out = (CUdeviceptr)g->aux[ref->idx].dst;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphConditionalHandleCreate(uint64_t *pHandle_out, CUgraph hGraph, void *ctx, unsigned int defaultLaunchValue, unsigned int flags) {
    (void)ctx;
    if (!pHandle_out || !hGraph || !gcl_cuda_rs_cond_valid_flags(flags)) { NLOG("[cond] handleCreate bad arg out=%p g=%p flags=%u\n", pHandle_out, hGraph, flags); return CUDA_ERROR_INVALID_VALUE; }
    gcl_graph *g = (gcl_graph *)hGraph;
    int dev = (g->dev >= 0 && g->dev < g_ndevs) ? g->dev : g_cur_dev;
    if (dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_DEVICE;
    gcl_drv_dev *dc = &g_devs[dev];
    EnterCriticalSection(&g_cs);
    if (!dc->cond_slab_host) {
        size_t bytes = (size_t)GCL_COND_SLAB_MAX * 16U;
        void *mem = NULL;
        if (cuMemAllocHost_v2(&mem, bytes) == CUDA_SUCCESS && mem) {
            uint64_t va = find_uva_va(mem, bytes, dev);
            uint32_t *defs = (uint32_t *)calloc(GCL_COND_SLAB_MAX, sizeof(uint32_t));
            uint8_t *asgn = (uint8_t *)calloc(GCL_COND_SLAB_MAX, sizeof(uint8_t));
            if (va && defs && asgn) {
                memset(mem, 0, bytes);
                dc->cond_slab_host = (uint8_t *)mem;
                dc->cond_slab_va = va;
                dc->cond_def = defs;
                dc->cond_assign = asgn;
            } else {
                free(defs); free(asgn);
                cuMemFreeHost(mem);
            }
        }
    }
    if (!dc->cond_slab_host || dc->cond_slab_used >= GCL_COND_SLAB_MAX) {
        LeaveCriticalSection(&g_cs);
        return CUDA_ERROR_OUT_OF_MEMORY;
    }
    uint32_t slot = dc->cond_slab_used++;
    dc->cond_def[slot] = defaultLaunchValue;
    dc->cond_assign[slot] = (uint8_t)(flags & 1U);
    *(volatile uint32_t *)(dc->cond_slab_host + (size_t)slot * 16U) = defaultLaunchValue;
    uint64_t va = dc->cond_slab_va + (uint64_t)slot * 16ULL;
    LeaveCriticalSection(&g_cs);
    if (g->cond_h_cnt < 64U) g->cond_h_slot[g->cond_h_cnt++] = slot;
    g->dev = dev;
    *pHandle_out = va;
    return CUDA_SUCCESS;
}
static CUresult gcl_graph_add_cond_node(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps, uint8_t *u) {
    CUresult edge_rc = gcl_check_parents((gcl_graph *)hGraph, deps, ndeps);
    if (edge_rc != CUDA_SUCCESS) return edge_rc;
    if (!hGraph || !u) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (g->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    uint64_t handle = *(const uint64_t *)(u + 0x00);
    uint32_t ctype  = *(const uint32_t *)(u + 0x08);
    uint32_t size   = *(const uint32_t *)(u + 0x0c);
    if (!gcl_cuda_rs_cond_valid_node(handle, ctype, size)) return CUDA_ERROR_INVALID_VALUE;
    gcl_cond_node *cn = (gcl_cond_node *)calloc(1, sizeof(*cn));
    if (!cn) return CUDA_ERROR_OUT_OF_MEMORY;
    cn->refcnt = 1;
    cn->handle = handle;
    cn->ctype = ctype;
    cn->size = size;
    for (uint32_t k = 0; k < size; k++) {
        CUresult cr = cuGraphCreate(&cn->bodies[k], 0);
        if (cr != CUDA_SUCCESS) {
            for (uint32_t j = 0; j < k; j++) cuGraphDestroy(cn->bodies[j]);
            free(cn);
            return cr;
        }
        ((gcl_graph *)cn->bodies[k])->dev = g->dev;
    }
    /* CUDA_CONDITIONAL_NODE_PARAMS.phGraph_out (+0x10) is OUT-only per cuda.h:2040. */
    *(CUgraph **)(u + 0x10) = cn->bodies;
    uint32_t idx = g->count++;
    memset(&g->aux[idx], 0, sizeof(g->aux[idx]));
    g->aux[idx].kind = 18;
    g->aux[idx].flags = GCL_AUX_FLAG_OWNED_SRC;
    g->aux[idx].src = (uint64_t)(uintptr_t)cn;
    g->aux[idx].dst = handle;
    g->node_seg_start[idx] = 0xFFFFFFFFU;
    gcl_record_parents(g, idx, deps, ndeps);
    g->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g };
    if (phGraphNode) *phGraphNode = (CUgraphNode)&g->meta->refs[idx];
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphAddNode(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps, void *nodeParams) {
    if (!hGraph || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    /* CUgraphNodeParams: +0x00 int type, +0x04 reserved[3], +0x10 union payload */
    int type = *(const int *)nodeParams;
    uint8_t *u = (uint8_t *)nodeParams + 0x10;
    if (type == 0) return cuGraphAddKernelNode_v2(phGraphNode, hGraph, deps, ndeps, u);
    if (type == 1) return cuGraphAddMemcpyNode(phGraphNode, hGraph, deps, ndeps, u + 16, NULL);
    if (type == 2) return cuGraphAddMemsetNode(phGraphNode, hGraph, deps, ndeps, u, NULL);
    if (type == 3) return cuGraphAddHostNode(phGraphNode, hGraph, deps, ndeps, u);
    if (type == 4) return cuGraphAddChildGraphNode(phGraphNode, hGraph, deps, ndeps, *(const CUgraph *)u);
    if (type == 5) return cuGraphAddEmptyNode(phGraphNode, hGraph, deps, ndeps);
    if (type == 6) return cuGraphAddEventWaitNode(phGraphNode, hGraph, deps, ndeps, *(const CUevent *)u);
    if (type == 7) return cuGraphAddEventRecordNode(phGraphNode, hGraph, deps, ndeps, *(const CUevent *)u);
    if (type == 10) return cuGraphAddMemAllocNode(phGraphNode, hGraph, deps, ndeps, (void *)u);
        if (type == 11) return cuGraphAddMemFreeNode(phGraphNode, hGraph, deps, ndeps, *(const CUdeviceptr *)u);
    if (type == 13) return gcl_graph_add_cond_node(phGraphNode, hGraph, deps, ndeps, u);
    NLOG("[cond] cuGraphAddNode unsupported type=%d\n", type);
    return CUDA_ERROR_NOT_SUPPORTED;
}
DLLEXPORT CUresult cuGraphAddNode_v2(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, const void *depData, size_t ndeps, void *nodeParams) {
    CUresult edge_rc = gcl_edge_data(depData, ndeps);
    if (edge_rc != CUDA_SUCCESS) return edge_rc;
    return cuGraphAddNode(phGraphNode, hGraph, deps, ndeps, nodeParams);
}
DLLEXPORT CUresult cuGraphNodeSetParams(CUgraphNode hNode, void *nodeParams) {
    if (!hNode || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    int type = *(const int *)nodeParams;
    const uint8_t *u = (const uint8_t *)nodeParams + 0x10;
    if (type == 0) return cuGraphKernelNodeSetParams_v2(hNode, u);
    if (type == 1) return cuGraphMemcpyNodeSetParams(hNode, u + 16);
    if (type == 2) return cuGraphMemsetNodeSetParams(hNode, u);
    if (type == 3) return cuGraphHostNodeSetParams(hNode, u);
    if (type == 6) return cuGraphEventWaitNodeSetEvent(hNode, *(const CUevent *)u);
    if (type == 7) return cuGraphEventRecordNodeSetEvent(hNode, *(const CUevent *)u);
    return CUDA_ERROR_NOT_SUPPORTED;
}
DLLEXPORT CUresult cuGraphExecNodeSetParams(CUgraphExec hGraphExec, CUgraphNode hNode, void *nodeParams) {
    if (!hGraphExec || !hNode || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    int type = *(const int *)nodeParams;
    const uint8_t *u = (const uint8_t *)nodeParams + 0x10;
    if (type == 0) return cuGraphExecKernelNodeSetParams_v2(hGraphExec, hNode, u);
    if (type == 1) return cuGraphExecMemcpyNodeSetParams(hGraphExec, hNode, u + 16, NULL);
    if (type == 2) return cuGraphExecMemsetNodeSetParams(hGraphExec, hNode, u, NULL);
    if (type == 3) return cuGraphExecHostNodeSetParams(hGraphExec, hNode, u);
    if (type == 4) return cuGraphExecChildGraphNodeSetParams(hGraphExec, hNode, *(const CUgraph *)u);
    if (type == 6) return cuGraphExecEventWaitNodeSetEvent(hGraphExec, hNode, *(const CUevent *)u);
    if (type == 7) return cuGraphExecEventRecordNodeSetEvent(hGraphExec, hNode, *(const CUevent *)u);
    return CUDA_ERROR_NOT_SUPPORTED;
}
DLLEXPORT CUresult cuStreamBeginCaptureToGraph(CUstream hStream, CUgraph hGraph, const CUgraphNode *deps, const void *depData, size_t ndeps, int mode) {
    (void)deps; (void)depData; (void)ndeps;
    if (!hGraph) return CUDA_ERROR_INVALID_VALUE;
    gcl_rs_graph_capture_mode_plan cplan;
    if (!gcl_cuda_rs_graph_validate_capture_mode(
            GCL_RS_CAP_OP_BEGIN, (uint32_t)g_capturing, mode, 1, 0, 1, &cplan))
        return CUDA_ERROR_INVALID_VALUE;
    if (cplan.cuda_rc != CUDA_SUCCESS) return (CUresult)cplan.cuda_rc;
    uint64_t cap_id = 0ULL;
    CUresult crc = (CUresult)gcl_cuda_rs_stream_begin_capture((uint64_t)(uintptr_t)hStream, mode, &cap_id);
    if (crc != CUDA_SUCCESS) return crc;
    g_capture_id = cap_id ? cap_id : (uint64_t)InterlockedIncrement64(&g_capture_seq);
    g_capturing = (int)cplan.next_state;
    g_cap_ev_rec = 0; g_cap_ev_wait = 0; g_cap_nstreams = 0;
    for (int i = 0; i < 32; ++i) { g_cap_stream_last[i] = -1; g_cap_stream_xdep[i] = -1; }
    gcl_cap_track_stream(hStream);
    if (g_cap_graph && g_cap_owns_graph) {
        if (g_cap_graph->meta && InterlockedDecrement(&g_cap_graph->meta->refcnt) == 0) free(g_cap_graph->meta);
        gcl_graph_free_aux_owned(g_cap_graph);
        free(g_cap_graph);
    }
    g_cap_owns_graph = 0;
    g_cap_graph = (gcl_graph *)hGraph;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamGetCaptureInfo_v3(CUstream hStream, int *captureStatus, unsigned long long *id_out, CUgraph *graph_out, const CUgraphNode **deps_out, const void **edgeData_out, size_t *ndeps_out) {
    (void)hStream;
    if (captureStatus) *captureStatus = gcl_is_capturing(hStream);
    if (id_out) *id_out = gcl_is_capturing(hStream) ? g_capture_id : 0;
    if (graph_out) *graph_out = gcl_is_capturing(hStream) ? (CUgraph)g_cap_graph : NULL;
    if (deps_out) *deps_out = NULL;
    if (edgeData_out) *edgeData_out = NULL;
    if (ndeps_out) *ndeps_out = 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamUpdateCaptureDependencies(CUstream hStream, CUgraphNode *deps, size_t ndeps, unsigned int flags) {
    if (ndeps > 64U) return CUDA_ERROR_OUT_OF_MEMORY;
    uint64_t sh = (uint64_t)(uintptr_t)hStream;
    if (gcl_cuda_rs_stream_is_valid(sh) && gcl_is_capturing(hStream)) {
        uint64_t d64[64];
        for (size_t i = 0; i < ndeps; ++i) d64[i] = deps ? (uint64_t)(uintptr_t)deps[i] : 0ULL;
        return (CUresult)gcl_cuda_rs_stream_update_capture_deps(sh, d64, ndeps, flags);
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamUpdateCaptureDependencies_v2(CUstream hStream, CUgraphNode *deps, const void *depData, size_t ndeps, unsigned int flags) {
    (void)depData;
    return cuStreamUpdateCaptureDependencies(hStream, deps, ndeps, flags);
}
DLLEXPORT CUresult cuMemAllocManaged(CUdeviceptr *dptr, size_t bytesize, unsigned int flags) {
    (void)flags;
    CUresult r = cuMemAlloc_v2(dptr, bytesize);
    if (r == CUDA_SUCCESS && dptr && *dptr) {
        uint64_t off = 0;
        gcl_drv_buf *b = find_buf_cur_first(*dptr, &off);
        if (b) b->is_managed = 1;
    }
    return r;
}
DLLEXPORT CUresult cuMemAdvise(CUdeviceptr devPtr, size_t count, int advice, CUdevice device) {
    (void)count;
    uint64_t off = 0;
    gcl_drv_buf *b = find_buf_cur_first(devPtr, &off);
    if (b) {
        if (advice == 1) b->advice_read_mostly = 1;
        else if (advice == 2) b->advice_read_mostly = 0;
        else if (advice == 3) b->advice_pref_loc = device;
        else if (advice == 4) b->advice_pref_loc = -1;
    }
    return CUDA_SUCCESS;
}
typedef struct { int type; int id; } gcl_mem_location_t;
DLLEXPORT CUresult cuMemAdvise_v2(CUdeviceptr devPtr, size_t count, int advice, gcl_mem_location_t location) {
    return cuMemAdvise(devPtr, count, advice, location.id);
}
DLLEXPORT CUresult cuMemPrefetchAsync_v2(CUdeviceptr devPtr, size_t count, gcl_mem_location_t location, unsigned int flags, CUstream hStream) {
    (void)flags;
    return cuMemPrefetchAsync(devPtr, count, location.id, hStream);
}
DLLEXPORT CUresult cuMemRangeGetAttribute(void *data, size_t dataSize, int attribute, CUdeviceptr devPtr, size_t count) {
    (void)count;
    if (!data || dataSize < 4) return CUDA_ERROR_INVALID_VALUE;
    uint64_t off = 0;
    gcl_drv_buf *b = find_buf_cur_first(devPtr, &off);
    int v = 0;
    if (attribute == 1) v = b ? b->advice_read_mostly : 0;
    else if (attribute == 2) v = b ? b->advice_pref_loc : -1;
    else if (attribute == 4) v = b ? b->dev : g_cur_dev;
    *(int *)data = v;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemRangeGetAttributes(void **data, size_t *dataSizes, int *attributes, size_t numAttributes, CUdeviceptr devPtr, size_t count) {
    if (!data || !dataSizes || !attributes) return CUDA_ERROR_INVALID_VALUE;
    for (size_t i = 0; i < numAttributes; i++) {
        CUresult r = cuMemRangeGetAttribute(data[i], dataSizes[i], attributes[i], devPtr, count);
        if (r != CUDA_SUCCESS) return r;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemcpyBatchAsync(CUdeviceptr *dsts, CUdeviceptr *srcs, size_t *sizes, size_t count, const void *attrs, size_t *attrsIdxs, size_t numAttrs, size_t *failIdx, CUstream hStream) {
    (void)attrs; (void)attrsIdxs; (void)numAttrs;
    if (!dsts || !srcs || !sizes) return CUDA_ERROR_INVALID_VALUE;
    for (size_t i = 0; i < count; i++) {
        CUresult r = cuMemcpyAsync(dsts[i], srcs[i], sizes[i], hStream);
        if (r != CUDA_SUCCESS) { if (failIdx) *failIdx = i; return r; }
    }
    return CUDA_SUCCESS;
}
/* CUDA 12.8/13 pointer operands. The array arm occupies the same 32 bytes. */
typedef struct {
    uint32_t type, pad;
    CUdeviceptr ptr;
    size_t pitch, rows;
    uint64_t location;
} gcl_batch_operand;
typedef struct {
    gcl_batch_operand src, dst;
    size_t width, height, depth;
    uint32_t order, flags;
} gcl_batch_op;
static CUresult gcl_batch_operand_check(const gcl_batch_operand *a, const gcl_batch_op *op) {
    if (a->type != 1) return CUDA_ERROR_NOT_SUPPORTED;
    size_t pitch = a->pitch ? a->pitch : op->width;
    size_t rows = a->rows ? a->rows : op->height;
    if (!a->ptr || pitch < op->width || rows < op->height ||
        pitch > SIZE_MAX / rows || pitch * rows > SIZE_MAX / op->depth)
        return CUDA_ERROR_INVALID_VALUE;
    size_t span = ((op->depth - 1) * rows + op->height - 1) * pitch + op->width;
    if (a->ptr > UINT64_MAX - span) return CUDA_ERROR_INVALID_VALUE;
    uint64_t off = 0;
    gcl_drv_buf *buf = find_buf_cur_first(a->ptr, &off);
    if (buf && (off > buf->len || span > buf->len - off)) return CUDA_ERROR_INVALID_VALUE;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemcpy3DBatchAsync(size_t numOps, const void *opList, size_t *failIdx, unsigned long long flags, CUstream hStream) {
    if (!numOps || !opList || flags || numOps > SIZE_MAX / sizeof(gcl_batch_op)) return CUDA_ERROR_INVALID_VALUE;
    const gcl_batch_op *ops = (const gcl_batch_op *)opList;
    size_t i;
    CUresult rc = CUDA_SUCCESS;
    for (i = 0; i < numOps; ++i) {
        const gcl_batch_op *op = &ops[i];
        if (!op->width || !op->height || !op->depth || op->order < 1 || op->order > 3) {
            rc = CUDA_ERROR_INVALID_VALUE; goto fail;
        }
        if (op->flags) { rc = CUDA_ERROR_NOT_SUPPORTED; goto fail; }
        rc = gcl_batch_operand_check(&op->src, op);
        if (rc != CUDA_SUCCESS) goto fail;
        rc = gcl_batch_operand_check(&op->dst, op);
        if (rc != CUDA_SUCCESS) goto fail;
    }
    for (i = 0; i < numOps; ++i) {
        const gcl_batch_op *op = &ops[i];
        gcl_cuda_memcpy3d m = {0};
        m.srcMemoryType = m.dstMemoryType = 4;
        m.srcDevice = op->src.ptr; m.dstDevice = op->dst.ptr;
        m.srcPitch = op->src.pitch; m.srcHeight = op->src.rows;
        m.dstPitch = op->dst.pitch; m.dstHeight = op->dst.rows;
        m.WidthInBytes = op->width; m.Height = op->height; m.Depth = op->depth;
        rc = cuMemcpy3DAsync_v2(&m, hStream);
        if (rc != CUDA_SUCCESS) goto fail;
    }
    return CUDA_SUCCESS;
fail:
    if (failIdx) *failIdx = i;
    return rc;
}
DLLEXPORT CUresult cuMemcpy3DBatchAsync_v2(size_t n, const void *ops, unsigned long long flags, CUstream stream) {
    return cuMemcpy3DBatchAsync(n, ops, NULL, flags, stream);
}
/* Pack pitched rows via two CE 2D transfers per tile. Both device mappings refer to the
 * same pinned storage. Never include a padding byte in either transfer. */
static CUresult gcl_peer_rows(int src, int dst, CUdeviceptr from, CUdeviceptr to,
                              size_t sp, size_t dp, size_t ss, size_t ds,
                              size_t lines, size_t depth, size_t bytes, int *used) {
    *used = 0;
    if (src == dst || bytes > GCL_P2P_CHUNK / 2 || (lines == 1 && depth == 1))
        return CUDA_SUCCESS;
    CUresult rc = flush_dev_batch(src);
    if (rc == CUDA_SUCCESS) rc = flush_dev_batch(dst);
    if (rc == CUDA_SUCCESS && g_devs[src].hw_pending) rc = sync_dev_hw(src);
    if (rc == CUDA_SUCCESS && g_devs[dst].hw_pending) rc = sync_dev_hw(dst);
    if (rc != CUDA_SUCCESS) return rc;
    if (gcl_p2p_ensure() != 0) return CUDA_ERROR_OUT_OF_MEMORY;
    uint64_t su = find_uva_va(g_p2p_stg[0], GCL_P2P_CHUNK, src);
    uint64_t du = find_uva_va(g_p2p_stg[0], GCL_P2P_CHUNK, dst);
    if (!su || !du) return CUDA_SUCCESS;
    /* Dense planes with gaps between slices become one 2D transfer.
     * Also flatten slices when both pitches continue across boundaries. */
    if (lines == 1) {
        lines = depth; depth = 1;
        sp = ss; dp = ds;
    } else if (sp * lines == ss && dp * lines == ds) {
        lines *= depth; depth = 1;
    }
    if (sp > INT32_MAX || dp > INT32_MAX) return CUDA_SUCCESS;
    *used = 1;
    size_t limit = GCL_P2P_CHUNK / bytes;
    if (limit > 65535U) limit = 65535U;
    for (size_t z = 0; z < depth; ++z) {
        for (size_t y = 0; y < lines; ) {
            size_t n = lines - y;
            if (n > limit) n = limit;
            struct { uint64_t src, dst; uint32_t sp, dp, width, height; }
                read2d = {from + z * ss + y * sp, su, (uint32_t)sp, (uint32_t)bytes,
                          (uint32_t)bytes, (uint32_t)n},
                write2d = {du, to + z * ds + y * dp, (uint32_t)bytes, (uint32_t)dp,
                           (uint32_t)bytes, (uint32_t)n};
            GCL6_VRAM_XFER rd = {GCL6_MAGIC, 0, 10U, 0, sizeof(read2d), (uintptr_t)&read2d, 0};
            GCL6_VRAM_XFER wr = {GCL6_MAGIC, 0, 10U, 0, sizeof(write2d), (uintptr_t)&write2d, 0};
            if (!gcl_p2p_dev_ioctl(src, g_devs[src].h, &rd) || rd.rep != sizeof(read2d) ||
                !gcl_p2p_dev_ioctl(dst, g_devs[dst].h, &wr) || wr.rep != sizeof(write2d))
                return CUDA_ERROR_UNKNOWN;
            gcl_peer_stat(1, src, dst, n * bytes);
            y += n;
        }
    }
    return CUDA_SUCCESS;
}

/* CUDA_MEMCPY3D_PEER has the CUDA_MEMCPY3D layout with the context
 * handles in the two reserved pointer slots. Check both volumes via
 * Rust `gcl_cuda_rs_plan_memcpy3d_peer` before issuing any transfer,
 * including on replay after allocation changes. */
static CUresult gcl_peer3d(const void *p, CUstream stream, int capture) {
    if (!p) return CUDA_ERROR_INVALID_VALUE;
    gcl_cuda_memcpy3d desc;
    memcpy(&desc, p, sizeof(desc));
    const gcl_cuda_memcpy3d *c = &desc;
    size_t w = c->WidthInBytes, h = c->Height, depth = c->Depth;
    if (!w || !h || !depth) return CUDA_SUCCESS;
    if (c->srcLOD || c->dstLOD) return CUDA_ERROR_INVALID_VALUE;
    if (c->srcMemoryType != 2 || c->dstMemoryType != 2) return CUDA_ERROR_NOT_SUPPORTED;
    int src = gcl_context_ordinal((CUcontext)c->reserved0);
    int dst = gcl_context_ordinal((CUcontext)c->reserved1);
    if (src < 0 || dst < 0) return CUDA_ERROR_INVALID_CONTEXT;
    uint64_t src_off = 0, dst_off = 0;
    gcl_drv_buf *sbuf = find_buf_dev(c->srcDevice, src, &src_off);
    gcl_drv_buf *dbuf = find_buf_dev(c->dstDevice, dst, &dst_off);
    if (!sbuf || !dbuf) return CUDA_ERROR_INVALID_VALUE;
    gcl_rs_memcpy3d_peer_in pin = {
        (uint64_t)c->srcDevice, src_off, sbuf->len,
        c->srcXInBytes, c->srcY, c->srcZ, c->srcPitch, c->srcHeight,
        (uint64_t)c->dstDevice, dst_off, dbuf->len,
        c->dstXInBytes, c->dstY, c->dstZ, c->dstPitch, c->dstHeight,
        w, h, depth
    };
    gcl_rs_memcpy3d_peer_plan plan;
    if (!gcl_cuda_rs_plan_memcpy3d_peer(&pin, &plan))
        return CUDA_ERROR_INVALID_VALUE;
    if (capture) {
        if (!g_cap_graph || g_cap_graph->count >= GCL_MAX_GRAPH_NODES)
            return CUDA_ERROR_OUT_OF_MEMORY;
        /* One graph node even when the volume has thousands of rows.
         * The descriptor is owned, the device data is read at launch. */
        void *copy = malloc(sizeof(desc));
        if (!copy) return CUDA_ERROR_OUT_OF_MEMORY;
        memcpy(copy, c, sizeof(desc));
        uint32_t idx = g_cap_graph->count;
        gcl_capture_push_aux(17, 0, 0, (uintptr_t)copy, sizeof(desc), g_cap_graph->dev, stream);
        g_cap_graph->aux[idx].flags |= GCL_AUX_FLAG_OWNED_SRC;
        return CUDA_SUCCESS;
    }
    if (plan.mode == GCL_RS_PEER3D_EMPTY) return CUDA_SUCCESS;
    if (plan.mode == GCL_RS_PEER3D_1D)
        return gcl_memcpy_peer_devs((CUdeviceptr)plan.dst_first, dst,
                                    (CUdeviceptr)plan.src_first, src, plan.total_bytes);
    size_t lines = plan.lines_per_slice;
    size_t bytes = plan.line_bytes;
    size_t ss = plan.src_slice_stride;
    size_t ds = plan.dst_slice_stride;
    CUdeviceptr from = (CUdeviceptr)plan.src_first;
    CUdeviceptr to = (CUdeviceptr)plan.dst_first;
    if (src != dst) {
        int used;
        AcquireSRWLockExclusive(&gcl_peer_transfer);
        CUresult rc = gcl_peer_rows(src, dst, from, to, c->srcPitch, c->dstPitch,
                                    ss, ds, lines, plan.depth, bytes, &used);
        ReleaseSRWLockExclusive(&gcl_peer_transfer);
        if (used || rc != CUDA_SUCCESS) return rc;
    }
    for (size_t z = 0; z < plan.depth; ++z) {
        for (size_t y = 0; y < lines; ++y) {
            CUresult r = gcl_memcpy_peer_devs(to + z * ds + y * c->dstPitch, dst,
                                              from + z * ss + y * c->srcPitch, src, bytes);
            if (r != CUDA_SUCCESS) return r;
        }
    }
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuMemcpy3DPeer(const void *pCopy) {
    return gcl_peer3d(pCopy, NULL, 0);
}
DLLEXPORT CUresult cuMemcpy3DPeerAsync(const void *pCopy, CUstream hStream) {
    return gcl_peer3d(pCopy, hStream, gcl_is_capturing(hStream));
}
DLLEXPORT CUresult cuEventElapsedTime_v2(float *pMilliseconds, CUevent hStart, CUevent hEnd) { return cuEventElapsedTime(pMilliseconds, hStart, hEnd); }
DLLEXPORT CUresult cuMemAllocPitch_v2(CUdeviceptr *dptr, size_t *pPitch, size_t WidthInBytes, size_t Height, unsigned int ElementSizeBytes) {
    return cuMemAllocPitch(dptr, pPitch, WidthInBytes, Height, ElementSizeBytes);
}
DLLEXPORT CUresult cuPointerSetAttribute(const void *value, int attribute, CUdeviceptr ptr) { (void)value; (void)attribute; (void)ptr; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuCtxSetFlags(unsigned int flags) {
    if (!g_ndevs || g_cur_dev < 0 || g_cur_dev >= g_ndevs) return CUDA_ERROR_INVALID_CONTEXT;
    return (CUresult)gcl_cuda_rs_pctx_set_flags(g_cur_dev, g_ndevs, flags);
}
DLLEXPORT CUresult cuLibraryGetManaged(CUdeviceptr *dptr, size_t *bytes, CUmodule library, const char *name) {
    return cuModuleGetGlobal_v2(dptr, bytes, library, name);
}
typedef gcl_rs_array_view gcl_array_t;
typedef struct { uint8_t res_desc[80]; uint32_t gcl_surf_tic_idx; int in_use; } gcl_surf_obj;

static const gcl_array_t *gcl_res_desc_array_view(const void *pResDesc) {
    const uint8_t *rd = (const uint8_t *)pResDesc;
    if (!rd || *(const uint32_t *)rd != 0U) return NULL;
    return *(const gcl_array_t *const *)(rd + 8);
}

DLLEXPORT CUresult cuTexObjectCreate(unsigned long long *pTexObject, const void *pResDesc, const void *pTexDesc, const void *pResViewDesc) {
    if (!pTexObject || !pResDesc || !pTexDesc) return CUDA_ERROR_INVALID_VALUE;
    int d = g_cur_dev;
    gcl_rs_tex_create_out out = {0};
    CUresult rc = (CUresult)gcl_cuda_rs_tex_obj_create(
        d, (const uint8_t *)pResDesc, (const uint8_t *)pTexDesc,
        (const uint8_t *)pResViewDesc, gcl_res_desc_array_view(pResDesc), &out);
    if (rc != CUDA_SUCCESS) return rc;
    if (out.upload_hw && d >= 0 && d < g_ndevs && g_devs[d].h != INVALID_HANDLE_VALUE) {
        drv_req(g_devs[d].h, GCL6_OP_TEX_SET, out.tic_idx, out.tsc_idx, out.blob, 64, NULL, NULL);
    }
    *pTexObject = out.handle;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuSurfObjectCreate(unsigned long long *pSurfObject, const void *pResDesc) {
    if (!pSurfObject || !pResDesc) return CUDA_ERROR_INVALID_VALUE;
    int d = g_cur_dev;
    gcl_surf_obj *s = (gcl_surf_obj *)calloc(1, sizeof(*s));
    if (!s) return CUDA_ERROR_OUT_OF_MEMORY;
    memcpy(s->res_desc, pResDesc, sizeof(s->res_desc));
    gcl_rs_surf_create_out out = {0};
    (void)gcl_cuda_rs_surf_obj_prepare(d, (const uint8_t *)pResDesc, gcl_res_desc_array_view(pResDesc), &out);
    if (out.upload_hw && out.tic_idx && d >= 0 && d < g_ndevs && g_devs[d].h != INVALID_HANDLE_VALUE) {
        drv_req(g_devs[d].h, GCL6_OP_TEX_SET, out.tic_idx, 0U, out.blob, 64, NULL, NULL);
    }
    s->gcl_surf_tic_idx = out.tic_idx;
    s->in_use = 1;
    *pSurfObject = (unsigned long long)(uintptr_t)s;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuSurfObjectDestroy(unsigned long long surfObject) {
    gcl_surf_obj *s = (gcl_surf_obj *)(uintptr_t)surfObject;
    if (s) {
        if (s->gcl_surf_tic_idx) gcl_cuda_rs_surf_obj_release(s->gcl_surf_tic_idx);
        free(s);
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuSurfObjectGetResourceDesc(void *pResDesc, unsigned long long surfObject) {
    gcl_surf_obj *s = (gcl_surf_obj *)(uintptr_t)surfObject;
    if (!s || !pResDesc) return CUDA_ERROR_INVALID_VALUE;
    memcpy(pResDesc, s->res_desc, sizeof(s->res_desc));
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuTexObjectDestroy(unsigned long long texObject) {
    return (CUresult)gcl_cuda_rs_tex_obj_destroy(texObject);
}
DLLEXPORT CUresult cuTexObjectGetResourceDesc(void *pResDesc, unsigned long long texObject) {
    return (CUresult)gcl_cuda_rs_tex_obj_get_res_desc(texObject, (uint8_t *)pResDesc);
}
DLLEXPORT CUresult cuTexObjectGetTextureDesc(void *pTexDesc, unsigned long long texObject) {
    return (CUresult)gcl_cuda_rs_tex_obj_get_tex_desc(texObject, (uint8_t *)pTexDesc);
}
DLLEXPORT CUresult cuTexObjectGetResourceViewDesc(void *pResViewDesc, unsigned long long texObject) {
    return (CUresult)gcl_cuda_rs_tex_obj_get_view_desc(texObject, (uint8_t *)pResViewDesc);
}
static CUresult gcl_array_alloc_from_plan(void **pHandle, const gcl_rs_array_plan *plan) {
    gcl_array_t *arr = (gcl_array_t *)calloc(1, sizeof(*arr));
    if (!arr) return CUDA_ERROR_OUT_OF_MEMORY;
    arr->w = plan->width; arr->h = plan->height; arr->d = plan->depth;
    arr->fmt = (int)plan->format; arr->chans = plan->channels; arr->flags = plan->flags;
    CUresult mr = cuMemAlloc_v2(&arr->dptr, plan->total_bytes);
    if (mr != CUDA_SUCCESS || arr->dptr == 0ULL) {
        free(arr);
        return (mr != CUDA_SUCCESS) ? mr : CUDA_ERROR_OUT_OF_MEMORY;
    }
    *pHandle = arr;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuArrayCreate_v2(void **pHandle, const void *pAllocateArray) {
    if (!pHandle || !pAllocateArray) return CUDA_ERROR_INVALID_VALUE;
    const struct { size_t Width, Height; int Format; unsigned int NumChannels; } *a = pAllocateArray;
    gcl_rs_array_plan plan = {0};
    CUresult rc = (CUresult)gcl_cuda_rs_array_plan_create(a->Width, a->Height, 1, (uint32_t)a->Format, a->NumChannels, 0U, &plan);
    return (rc != CUDA_SUCCESS) ? rc : gcl_array_alloc_from_plan(pHandle, &plan);
}
DLLEXPORT CUresult cuArray3DCreate_v2(void **pHandle, const void *pAllocateArray) {
    if (!pHandle || !pAllocateArray) return CUDA_ERROR_INVALID_VALUE;
    const struct { size_t Width, Height, Depth; int Format; unsigned int NumChannels, Flags; } *a = pAllocateArray;
    gcl_rs_array_plan plan = {0};
    CUresult rc = (CUresult)gcl_cuda_rs_array_plan_create(a->Width, a->Height, a->Depth, (uint32_t)a->Format, a->NumChannels, a->Flags, &plan);
    return (rc != CUDA_SUCCESS) ? rc : gcl_array_alloc_from_plan(pHandle, &plan);
}
DLLEXPORT CUresult cuArrayDestroy(void *hArray) {
    gcl_array_t *arr = (gcl_array_t *)hArray;
    if (arr) { if (arr->dptr) cuMemFree_v2(arr->dptr); free(arr); }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuArrayGetDescriptor_v2(void *pArrayDescriptor, void *hArray) {
    gcl_array_t *arr = (gcl_array_t *)hArray;
    if (!arr || !pArrayDescriptor) return CUDA_ERROR_INVALID_VALUE;
    struct { size_t Width, Height; int Format; unsigned int NumChannels; } *o = pArrayDescriptor;
    o->Width = arr->w; o->Height = arr->h; o->Format = arr->fmt; o->NumChannels = arr->chans;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuArray3DGetDescriptor_v2(void *pArrayDescriptor, void *hArray) {
    gcl_array_t *arr = (gcl_array_t *)hArray;
    if (!arr || !pArrayDescriptor) return CUDA_ERROR_INVALID_VALUE;
    struct { size_t Width, Height, Depth; int Format; unsigned int NumChannels, Flags; } *o = pArrayDescriptor;
    o->Width = arr->w; o->Height = arr->h; o->Depth = arr->d; o->Format = arr->fmt; o->NumChannels = arr->chans; o->Flags = arr->flags;
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuMipmappedArrayCreate(void **pHandle, const void *pMipmappedArrayDesc, unsigned int numMipmapLevels) {
    if (!pHandle || !pMipmappedArrayDesc) return CUDA_ERROR_INVALID_VALUE;
    const struct { size_t Width, Height, Depth; int Format; unsigned int NumChannels, Flags; } *d = pMipmappedArrayDesc;
    gcl_rs_array_plan plans[16];
    CUresult rc = (CUresult)gcl_cuda_rs_array_plan_mipmap(d->Width, d->Height, d->Depth, (uint32_t)d->Format, d->NumChannels, d->Flags, numMipmapLevels, plans);
    if (rc != CUDA_SUCCESS) return rc;
    gcl_mip_array_t *m = (gcl_mip_array_t *)calloc(1, sizeof(*m));
    if (!m) return CUDA_ERROR_OUT_OF_MEMORY;
    m->num_levels = numMipmapLevels;
    for (unsigned int i = 0; i < numMipmapLevels; i++) {
        CUresult r = gcl_array_alloc_from_plan(&m->levels[i], &plans[i]);
        if (r != CUDA_SUCCESS) {
            for (unsigned int j = 0; j < i; j++) cuArrayDestroy(m->levels[j]);
            free(m);
            return r;
        }
    }
    *pHandle = m;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMipmappedArrayDestroy(void *hMipmappedArray) {
    gcl_mip_array_t *m = (gcl_mip_array_t *)hMipmappedArray;
    if (!m) return CUDA_SUCCESS;
    for (unsigned int i = 0; i < m->num_levels; i++) { if (m->levels[i]) cuArrayDestroy(m->levels[i]); }
    free(m);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMipmappedArrayGetLevel(void **pLevelArray, void *hMipmappedArray, unsigned int level) {
    gcl_mip_array_t *m = (gcl_mip_array_t *)hMipmappedArray;
    if (!pLevelArray || !m || level >= m->num_levels) return CUDA_ERROR_INVALID_VALUE;
    *pLevelArray = m->levels[level];
    return CUDA_SUCCESS;
}

/* ===== Real Cross-Process Hardware CUDA IPC (Memory & Events) ===== */
static int gcl_ipc_req(HANDLE h, uint64_t hdr[8], uint64_t rep[8]) {
    GCL6_REQ_PKT pkt = { 0 };
    DWORD ret = 0;
    pkt.hdr_ptr = (uint64_t)(uintptr_t)hdr; pkt.hdr_bytes = 64;
    pkt.rep_ptr = (uint64_t)(uintptr_t)rep; pkt.rep_bytes = 64;
    return gcl_ioctl(h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL);
}
static volatile LONG g_ipc_ev_seq = 0;

DLLEXPORT CUresult cuIpcGetMemHandle(void *pHandle, CUdeviceptr dptr) {
    if (!pHandle || !dptr) return CUDA_ERROR_INVALID_VALUE;
    uint64_t off = 0;
    gcl_drv_buf *b = find_buf_cur_first(dptr, &off);
    if (!b || b->dev < 0 || b->dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    flush_all_batches();
    if (g_devs[b->dev].hw_pending) sync_dev_hw(b->dev);
    uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_IPC_EXPORT, (uint64_t)b->id, 0,0,0,0,0 };
    uint64_t rep[8] = { 0 };
    if (!gcl_ipc_req(g_devs[b->dev].h, hdr, rep) || rep[2] == 0ULL) return CUDA_ERROR_NOT_SUPPORTED;
    return (CUresult)gcl_cuda_rs_ipc_mem_encode(rep[2], rep[3], off, rep[4], (uint32_t)b->dev, (uint8_t *)pHandle);
}

static CUresult gcl_ipc_open_mem_ptr(CUdeviceptr *pdptr, const void *handlePtr, unsigned int Flags) {
    (void)Flags;
    if (!pdptr || !handlePtr) return CUDA_ERROR_INVALID_VALUE;
    gcl_rs_ipc_mem_fields wf;
    CUresult drc = (CUresult)gcl_cuda_rs_ipc_mem_decode((const uint8_t *)handlePtr, g_ndevs, g_cur_dev, &wf);
    if (drc != CUDA_SUCCESS) return drc;
    int dev = wf.resolved_dev;
    uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_IPC_IMPORT, wf.token, 0,0,0,0,0 };
    uint64_t rep[8] = { 0 };
    if (!gcl_ipc_req(g_devs[dev].h, hdr, rep) || rep[2] == 0ULL) return CUDA_ERROR_INVALID_VALUE;
    uint64_t resolved_va = 0ULL;
    if (gcl_cuda_rs_ipc_mem_resolve_dptr(rep[3], rep[4], wf.offset, &resolved_va) != CUDA_SUCCESS) {
        uint64_t ch[8] = { GCL6_MAGIC, GCL6_OP_IPC_CLOSE, rep[2], 0,0,0,0,0 }, cr[8] = { 0 };
        gcl_ipc_req(g_devs[dev].h, ch, cr);
        return CUDA_ERROR_INVALID_VALUE;
    }
    EnterCriticalSection(&g_cs);
    int slot = -1;
    for (int i = 0; i < GCL_MAX_BUFS; i++) {
        if (!g_bufs[i].used) { slot = i; break; }
    }
    if (slot < 0) {
        LeaveCriticalSection(&g_cs);
        uint64_t ch[8] = { GCL6_MAGIC, GCL6_OP_IPC_CLOSE, rep[2], 0,0,0,0,0 }, cr[8] = { 0 };
        gcl_ipc_req(g_devs[dev].h, ch, cr);
        return CUDA_ERROR_OUT_OF_MEMORY;
    }
    memset(&g_bufs[slot], 0, sizeof(g_bufs[slot]));
    g_bufs[slot].id = (uint32_t)rep[2];
    g_bufs[slot].va = rep[3];
    g_bufs[slot].len = (size_t)rep[4];
    g_bufs[slot].vram_pa = rep[5];
    g_bufs[slot].dev = dev;
    g_bufs[slot].used = 1;
    g_bufs[slot].is_ipc = 1;
    gcl_buf_note_slot(slot);
    LeaveCriticalSection(&g_cs);
    *pdptr = (CUdeviceptr)resolved_va;
    return CUDA_SUCCESS;
}
/* Note: CUDA passes 64-byte CUipcMemHandle by value on x64 Windows (which ABI passes as hidden pointer)! */
typedef struct { char reserved[64]; } GCL_CUipcHandle64;
DLLEXPORT CUresult cuIpcOpenMemHandle_abi(CUdeviceptr *pdptr, GCL_CUipcHandle64 handle, unsigned int Flags) {
    return gcl_ipc_open_mem_ptr(pdptr, &handle, Flags);
}
DLLEXPORT CUresult cuIpcCloseMemHandle(CUdeviceptr dptr) {
    if (!dptr) return CUDA_ERROR_INVALID_VALUE;
    flush_all_batches();
    EnterCriticalSection(&g_cs);
    for (int i = 0; i < GCL_MAX_BUFS; i++) {
        if (g_bufs[i].used && g_bufs[i].is_ipc &&
            (uint64_t)dptr >= g_bufs[i].va && (uint64_t)dptr < g_bufs[i].va + g_bufs[i].len) {
            uint32_t bid = g_bufs[i].id;
            int dev = g_bufs[i].dev;
            g_bufs[i].used = 0;
            g_bufs[i].is_ipc = 0;
            LeaveCriticalSection(&g_cs);
            if (dev >= 0 && dev < g_ndevs) {
                if (g_devs[dev].hw_pending) sync_dev_hw(dev);
                uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_IPC_CLOSE, (uint64_t)bid, 0,0,0,0,0 };
                uint64_t rep[8] = { 0 };
                gcl_ipc_req(g_devs[dev].h, hdr, rep);
            }
            return CUDA_SUCCESS;
        }
    }
    LeaveCriticalSection(&g_cs);
    return CUDA_ERROR_INVALID_VALUE;
}
DLLEXPORT CUresult cuIpcGetEventHandle(void *pHandle, CUevent event) {
    if (!pHandle || !event) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_event *ev = (gcl_drv_event *)event;
    if (!(ev->flags & 4U)) return CUDA_ERROR_INVALID_HANDLE;
    if (!ev->ipc_ev) {
        LONG seq = InterlockedIncrement(&g_ipc_ev_seq);
        snprintf(ev->ipc_name, sizeof(ev->ipc_name), "Local\\GclIpcEv_%lu_%ld", (unsigned long)GetCurrentProcessId(), (long)seq);
        ev->ipc_ev = CreateEventA(NULL, TRUE, TRUE, ev->ipc_name);
        if (!ev->ipc_ev) return CUDA_ERROR_OUT_OF_MEMORY;
    }
    return (CUresult)gcl_cuda_rs_ipc_ev_encode((uint32_t)ev->dev, ev->flags, (const uint8_t *)ev->ipc_name, sizeof(ev->ipc_name), (uint8_t *)pHandle);
}
DLLEXPORT CUresult cuIpcOpenEventHandle_abi(CUevent *phEvent, GCL_CUipcHandle64 handle) {
    if (!phEvent) return CUDA_ERROR_INVALID_VALUE;
    gcl_rs_ipc_ev_fields wf;
    CUresult drc = (CUresult)gcl_cuda_rs_ipc_ev_decode((const uint8_t *)&handle, &wf);
    if (drc != CUDA_SUCCESS) return drc;
    HANDLE h = OpenEventA(EVENT_ALL_ACCESS, FALSE, wf.name);
    if (!h) h = OpenEventA(SYNCHRONIZE | EVENT_MODIFY_STATE, FALSE, wf.name);
    if (!h) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_event *ev = (gcl_drv_event *)calloc(1, sizeof(*ev));
    if (!ev) { CloseHandle(h); return CUDA_ERROR_OUT_OF_MEMORY; }
    ev->dev = (int)wf.dev;
    ev->flags = wf.flags;
    ev->ipc_ev = h;
    strncpy(ev->ipc_name, wf.name, sizeof(ev->ipc_name) - 1);
    *phEvent = ev;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemExportToShareableHandle(void *shareableHandle, uint64_t handle, int handleType, unsigned long long flags) {
    (void)handleType; (void)flags;
    if (!shareableHandle || !handle) return CUDA_ERROR_INVALID_VALUE;
    *(uint64_t *)shareableHandle = handle;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemImportFromShareableHandle(uint64_t *handle, void *osHandle, int shHandleType) {
    (void)shHandleType;
    if (!handle || !osHandle) return CUDA_ERROR_INVALID_VALUE;
    *handle = (uint64_t)(uintptr_t)osHandle;
    return CUDA_SUCCESS;
}

/* ===== CUDA Profiler API (no-op stubs for Hashcat / profiler-aware apps) ===== */
DLLEXPORT CUresult cuProfilerInitialize(const char *configFile, const char *outputFile, int outputMode) {
    (void)configFile;
    (void)outputFile;
    (void)outputMode;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuProfilerStart(void) {
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuProfilerStop(void) {
    return CUDA_SUCCESS;
}

/* ===== Dynamic symbol lookup for CUDA 11.3-13.5 ===== */
DLLEXPORT CUresult cuGetProcAddress(const char *symbol, void **pfn, int cudaVersion, uint64_t flags);
DLLEXPORT CUresult cuGetProcAddress_v2(const char *symbol, void **pfn, int cudaVersion, uint64_t flags, int *symbolStatus);
struct gcl_sym { const char *name; void *fn; };
static const struct gcl_sym g_syms[] = {
    { "cuDeviceGetDefaultMemPool", (void *)cuDeviceGetDefaultMemPool },
    { "cuDeviceGetMemPool", (void *)cuDeviceGetMemPool },
    { "cuDeviceSetMemPool", (void *)cuDeviceSetMemPool },
    { "cuMemPoolCreate", (void *)cuMemPoolCreate },
    { "cuMemPoolDestroy", (void *)cuMemPoolDestroy },
    { "cuMemPoolTrimTo", (void *)cuMemPoolTrimTo },
    { "cuMemPoolSetAttribute", (void *)cuMemPoolSetAttribute },
    { "cuMemPoolGetAttribute", (void *)cuMemPoolGetAttribute },
    { "cuMemAllocAsync", (void *)cuMemAllocAsync },
    { "cuMemAllocFromPoolAsync", (void *)cuMemAllocFromPoolAsync },
    { "cuMemFreeAsync", (void *)cuMemFreeAsync },
    { "cuGraphCreate", (void *)cuGraphCreate },
    { "cuGraphDestroy", (void *)cuGraphDestroy },
    { "cuGraphAddEmptyNode", (void *)cuGraphAddEmptyNode },
    { "cuGraphAddKernelNode", (void *)cuGraphAddKernelNode },
    { "cuGraphInstantiate", (void *)cuGraphInstantiate },
    { "cuGraphInstantiate_v2", (void *)cuGraphInstantiate_v2 },
    { "cuGraphInstantiateWithFlags", (void *)cuGraphInstantiateWithFlags },
    { "cuGraphExecDestroy", (void *)cuGraphExecDestroy },
    { "cuGraphLaunch", (void *)cuGraphLaunch },
    { "cuStreamBeginCapture", (void *)cuStreamBeginCapture },
    { "cuStreamBeginCapture_v2", (void *)cuStreamBeginCapture_v2 },
    { "cuStreamEndCapture", (void *)cuStreamEndCapture },
    { "cuStreamIsCapturing", (void *)cuStreamIsCapturing },
    { "cuStreamWaitEvent", (void *)cuStreamWaitEvent },
    { "cuStreamAttachMemAsync", (void *)cuStreamAttachMemAsync },
    { "cuCtxGetLimit", (void *)cuCtxGetLimit },
    { "cuCtxSetLimit", (void *)cuCtxSetLimit },
    { "cuCtxResetPersistingL2Cache", (void *)cuCtxResetPersistingL2Cache },
    { "cuStreamGetFlags", (void *)cuStreamGetFlags },
    { "cuStreamGetPriority", (void *)cuStreamGetPriority },
    { "cuStreamGetCtx", (void *)cuStreamGetCtx },
    { "cuStreamGetCtx_v2", (void *)cuStreamGetCtx_v2 },
    { "cuGreenCtxGetId", (void *)cuGreenCtxGetId },
    { "cuStreamGetId", (void *)cuStreamGetId },
    { "cuStreamGetAttribute", (void *)cuStreamGetAttribute },
    { "cuStreamSetAttribute", (void *)cuStreamSetAttribute },
    { "cuStreamCopyAttributes", (void *)cuStreamCopyAttributes },
    { "cuMemPoolSetAccess", (void *)cuMemPoolSetAccess },
    { "cuMemPoolGetAccess", (void *)cuMemPoolGetAccess },
    { "cuModuleGetGlobal", (void *)cuModuleGetGlobal_v2 },
    { "cuModuleGetGlobal_v2", (void *)cuModuleGetGlobal_v2 },
    { "cuFuncGetName", (void *)cuFuncGetName },
    { "cuKernelGetName", (void *)cuKernelGetName },
    { "cuPointerGetAttributes", (void *)cuPointerGetAttributes },
    { "cuStreamCreateWithPriority", (void *)cuStreamCreateWithPriority },
    { "cuStreamGetDevice", (void *)cuStreamGetDevice },
    { "cuEventRecordWithFlags", (void *)cuEventRecordWithFlags },
    { "cuThreadExchangeStreamCaptureMode", (void *)cuThreadExchangeStreamCaptureMode },
    { "cuStreamGetCaptureInfo", (void *)cuStreamGetCaptureInfo },
    { "cuStreamGetCaptureInfo_v2", (void *)cuStreamGetCaptureInfo_v2 },
    { "cuOccupancyAvailableDynamicSMemPerBlock", (void *)cuOccupancyAvailableDynamicSMemPerBlock },
    { "cuLibraryGetGlobal", (void *)cuLibraryGetGlobal },
    { "cuLaunchKernelEx", (void *)cuLaunchKernelEx },
    { "cuOccupancyMaxActiveBlocksPerMultiprocessor", (void *)cuOccupancyMaxActiveBlocksPerMultiprocessor },
    { "cuOccupancyMaxActiveBlocksPerMultiprocessorWithFlags", (void *)cuOccupancyMaxActiveBlocksPerMultiprocessorWithFlags },
    { "cuMemHostGetFlags", (void *)cuMemHostGetFlags },
    { "cuCtxDetach", (void *)cuCtxDetach },
    { "cuLaunchCooperativeKernel", (void *)cuLaunchCooperativeKernel },
    { "cuMemAllocPitch", (void *)cuMemAllocPitch },
    { "cuDeviceGetTexture1DLinearMaxWidth", (void *)cuDeviceGetTexture1DLinearMaxWidth },
    { "cuFlushGPUDirectRDMAWrites", (void *)cuFlushGPUDirectRDMAWrites },
    { "cuLinkCreate_v2", (void *)cuLinkCreate_v2 },
    { "cuLinkAddData_v2", (void *)cuLinkAddData_v2 },
    { "cuLinkComplete", (void *)cuLinkComplete },
    { "cuLinkDestroy", (void *)cuLinkDestroy },
    { "cuMemGetAllocationGranularity", (void *)cuMemGetAllocationGranularity },
    { "cuMemAddressReserve", (void *)cuMemAddressReserve },
    { "cuMemAddressFree", (void *)cuMemAddressFree },
    { "cuMemCreate", (void *)cuMemCreate },
    { "cuMemRelease", (void *)cuMemRelease },
    { "cuMemMap", (void *)cuMemMap },
    { "cuMemUnmap", (void *)cuMemUnmap },
    { "cuMemSetAccess", (void *)cuMemSetAccess },
    { "cuMemGetAccess", (void *)cuMemGetAccess },
    { "cuMemRetainAllocationHandle", (void *)cuMemRetainAllocationHandle },
    { "cuMemGetAllocationPropertiesFromHandle", (void *)cuMemGetAllocationPropertiesFromHandle },
    { "cuLinkAddFile_v2", (void *)cuLinkAddFile_v2 },
    { "cuKernelGetLibrary", (void *)cuKernelGetLibrary },
    { "cuDevicePrimaryCtxRelease_v2", (void *)cuDevicePrimaryCtxRelease_v2 },
    { "cuDevicePrimaryCtxReset_v2", (void *)cuDevicePrimaryCtxReset_v2 },
    { "cuDevicePrimaryCtxSetFlags_v2", (void *)cuDevicePrimaryCtxSetFlags_v2 },
    { "cuCtxCreate_v4", (void *)cuCtxCreate_v4 },
    { "cuMemsetD16", (void *)cuMemsetD16_v2 },
    { "cuMemsetD16_v2", (void *)cuMemsetD16_v2 },
    { "cuMemsetD16Async", (void *)cuMemsetD16Async },
    { "cuMemsetD32", (void *)cuMemsetD32_v2 },
    { "cuMemsetD32_v2", (void *)cuMemsetD32_v2 },
    { "cuMemsetD32Async", (void *)cuMemsetD32Async },
    { "cuLaunchHostFunc", (void *)cuLaunchHostFunc },
    { "cuStreamWaitValue32", (void *)cuStreamWaitValue32 },
    { "cuStreamWaitValue32_v2", (void *)cuStreamWaitValue32_v2 },
    { "cuStreamWriteValue32", (void *)cuStreamWriteValue32 },
    { "cuStreamWriteValue32_v2", (void *)cuStreamWriteValue32_v2 },
    { "cuStreamBatchMemOp", (void *)cuStreamBatchMemOp },
    { "cuStreamBatchMemOp_v2", (void *)cuStreamBatchMemOp_v2 },
    { "cuGraphAddHostNode", (void *)cuGraphAddHostNode },
    { "cuGraphKernelNodeGetParams", (void *)cuGraphKernelNodeGetParams },
    { "cuGraphKernelNodeGetParams_v2", (void *)cuGraphKernelNodeGetParams_v2 },
    { "cuGraphKernelNodeSetParams", (void *)cuGraphKernelNodeSetParams },
    { "cuGraphKernelNodeSetParams_v2", (void *)cuGraphKernelNodeSetParams_v2 },
    { "cuGraphExecKernelNodeSetParams", (void *)cuGraphExecKernelNodeSetParams },
    { "cuGraphExecKernelNodeSetParams_v2", (void *)cuGraphExecKernelNodeSetParams_v2 },
    { "cuGraphExecUpdate", (void *)cuGraphExecUpdate },
    { "cuGraphExecUpdate_v2", (void *)cuGraphExecUpdate_v2 },
    { "cuGraphGetNodes", (void *)cuGraphGetNodes },
    { "cuGraphNodeGetType", (void *)cuGraphNodeGetType },
    { "cuMemcpy2D", (void *)cuMemcpy2D_v2 },
    { "cuMemcpy2D_v2", (void *)cuMemcpy2D_v2 },
    { "cuMemcpy2DAsync", (void *)cuMemcpy2DAsync_v2 },
    { "cuMemcpy2DAsync_v2", (void *)cuMemcpy2DAsync_v2 },
    { "cuTensorMapEncodeTiled", (void *)cuTensorMapEncodeTiled },
    { "cuTensorMapEncodeIm2col", (void *)cuTensorMapEncodeIm2col },
    { "cuTensorMapReplaceAddress", (void *)cuTensorMapReplaceAddress },
    { "cuDeviceGetDevResource", (void *)cuDeviceGetDevResource },
    { "cuCtxGetDevResource", (void *)cuCtxGetDevResource },
    { "cuGreenCtxGetDevResource", (void *)cuGreenCtxGetDevResource },
    { "cuDevSmResourceSplitByCount", (void *)cuDevSmResourceSplitByCount },
    { "cuDevResourceGenerateDesc", (void *)cuDevResourceGenerateDesc },
    { "cuGreenCtxCreate", (void *)cuGreenCtxCreate },
    { "cuGreenCtxDestroy", (void *)cuGreenCtxDestroy },
    { "cuGreenCtxRecordEvent", (void *)cuGreenCtxRecordEvent },
    { "cuGreenCtxWaitEvent", (void *)cuGreenCtxWaitEvent },
    { "cuGreenCtxStreamCreate", (void *)cuGreenCtxStreamCreate },
    { "cuCtxFromGreenCtx", (void *)cuCtxFromGreenCtx },
    { "cuStreamGetGreenCtx", (void *)cuStreamGetGreenCtx },
    { "cuStreamGetDevResource", (void *)cuStreamGetDevResource },
    { "cuMemPrefetchAsync", (void *)cuMemPrefetchAsync },
    { "cuGetProcAddress", (void *)cuGetProcAddress },
    { "cuGetProcAddress_v2", (void *)cuGetProcAddress_v2 },
    { "cuGetExportTable", (void *)cuGetExportTable },
    { "cuLibraryLoadData", (void *)cuLibraryLoadData },
    { "cuLibraryUnload", (void *)cuLibraryUnload },
    { "cuLibraryGetKernel", (void *)cuLibraryGetKernel },
    { "cuLibraryGetModule", (void *)cuLibraryGetModule },
    { "cuKernelGetFunction", (void *)cuKernelGetFunction },
    { "cuKernelGetAttribute", (void *)cuKernelGetAttribute },
    { "cuKernelSetAttribute", (void *)cuKernelSetAttribute },
    { "cuKernelSetCacheConfig", (void *)cuKernelSetCacheConfig },
    { "cuModuleGetLoadingMode", (void *)cuModuleGetLoadingMode },
    { "cuCtxGetFlags", (void *)cuCtxGetFlags },
    { "cuCtxGetCacheConfig", (void *)cuCtxGetCacheConfig },
    { "cuCtxSetCacheConfig", (void *)cuCtxSetCacheConfig },
    { "cuCtxGetSharedMemConfig", (void *)cuCtxGetSharedMemConfig },
    { "cuCtxSetSharedMemConfig", (void *)cuCtxSetSharedMemConfig },
    { "cuCtxGetStreamPriorityRange", (void *)cuCtxGetStreamPriorityRange },
    { "cuDeviceGetLuid", (void *)cuDeviceGetLuid },
    { "cuD3D11GetDevice", (void *)cuD3D11GetDevice },
    { "cuD3D11GetDevices", (void *)cuD3D11GetDevices },
    { "cuGLInit", (void *)cuGLInit },
    { "cuGLGetDevices", (void *)cuGLGetDevices_v2 },
    { "cuGLGetDevices_v2", (void *)cuGLGetDevices_v2 },
    { "cuGraphicsD3D11RegisterResource", (void *)cuGraphicsD3D11RegisterResource },
    { "cuGraphicsGLRegisterBuffer", (void *)cuGraphicsGLRegisterBuffer },
    { "cuGraphicsGLRegisterImage", (void *)cuGraphicsGLRegisterImage },
    { "cuGraphicsResourceSetMapFlags", (void *)cuGraphicsResourceSetMapFlags_v2 },
    { "cuGraphicsResourceSetMapFlags_v2", (void *)cuGraphicsResourceSetMapFlags_v2 },
    { "cuGraphicsMapResources", (void *)cuGraphicsMapResources },
    { "cuGraphicsUnmapResources", (void *)cuGraphicsUnmapResources },
    { "cuGraphicsUnregisterResource", (void *)cuGraphicsUnregisterResource },
    { "cuGraphicsResourceGetMappedPointer", (void *)cuGraphicsResourceGetMappedPointer_v2 },
    { "cuGraphicsResourceGetMappedPointer_v2", (void *)cuGraphicsResourceGetMappedPointer_v2 },
    { "cuGraphicsSubResourceGetMappedArray", (void *)cuGraphicsSubResourceGetMappedArray },
    { "cuGraphicsResourceGetMappedMipmappedArray", (void *)cuGraphicsResourceGetMappedMipmappedArray },
    { "cuDeviceGetByPCIBusId", (void *)cuDeviceGetByPCIBusId },
    { "cuDeviceGetP2PAttribute", (void *)cuDeviceGetP2PAttribute },
    { "cuMemHostAlloc", (void *)cuMemHostAlloc },
    { "cuMemHostRegister", (void *)cuMemHostRegister_v2 },
    { "cuMemHostRegister_v2", (void *)cuMemHostRegister_v2 },
    { "cuMemHostUnregister", (void *)cuMemHostUnregister },
    { "cuMemHostGetDevicePointer", (void *)cuMemHostGetDevicePointer_v2 },
    { "cuMemHostGetDevicePointer_v2", (void *)cuMemHostGetDevicePointer_v2 },
    { "cuMemGetAddressRange", (void *)cuMemGetAddressRange_v2 },
    { "cuMemGetAddressRange_v2", (void *)cuMemGetAddressRange_v2 },
    { "cuFuncGetAttribute", (void *)cuFuncGetAttribute },
    { "cuFuncSetAttribute", (void *)cuFuncSetAttribute },
    { "cuFuncSetCacheConfig", (void *)cuFuncSetCacheConfig },
    { "cuFuncSetSharedMemConfig", (void *)cuFuncSetSharedMemConfig },
    { "cuMemcpy", (void *)cuMemcpy },
    { "cuMemcpyAsync", (void *)cuMemcpyAsync },
    { "cuPointerGetAttribute", (void *)cuPointerGetAttribute },
    { "cuInit", (void *)cuInit },
    { "cuDriverGetVersion", (void *)cuDriverGetVersion },
    { "cuDeviceGetCount", (void *)cuDeviceGetCount },
    { "cuDeviceGet", (void *)cuDeviceGet },
    { "cuDeviceGetName", (void *)cuDeviceGetName },
    { "cuDeviceTotalMem", (void *)cuDeviceTotalMem_v2 },
    { "cuDeviceTotalMem_v2", (void *)cuDeviceTotalMem_v2 },
    { "cuDeviceComputeCapability", (void *)cuDeviceComputeCapability },
    { "cuDeviceGetAttribute", (void *)cuDeviceGetAttribute },
    { "cuDeviceGetPCIBusId", (void *)cuDeviceGetPCIBusId },
    { "cuDeviceGetUuid", (void *)cuDeviceGetUuid_v2 },
    { "cuDeviceGetUuid_v2", (void *)cuDeviceGetUuid_v2 },
    { "cuDevicePrimaryCtxRetain", (void *)cuDevicePrimaryCtxRetain },
    { "cuDevicePrimaryCtxRelease", (void *)cuDevicePrimaryCtxRelease },
    { "cuDevicePrimaryCtxReset", (void *)cuDevicePrimaryCtxReset },
    { "cuDevicePrimaryCtxSetFlags", (void *)cuDevicePrimaryCtxSetFlags },
    { "cuDevicePrimaryCtxGetState", (void *)cuDevicePrimaryCtxGetState },
    { "cuCtxCreate", (void *)cuCtxCreate_v2 },
    { "cuCtxCreate_v2", (void *)cuCtxCreate_v2 },
    { "cuCtxDestroy", (void *)cuCtxDestroy_v2 },
    { "cuCtxDestroy_v2", (void *)cuCtxDestroy_v2 },
    { "cuCtxGetCurrent", (void *)cuCtxGetCurrent },
    { "cuCtxSetCurrent", (void *)cuCtxSetCurrent },
    { "cuCtxPushCurrent", (void *)cuCtxPushCurrent_v2 },
    { "cuCtxPushCurrent_v2", (void *)cuCtxPushCurrent_v2 },
    { "cuCtxPopCurrent", (void *)cuCtxPopCurrent_v2 },
    { "cuCtxPopCurrent_v2", (void *)cuCtxPopCurrent_v2 },
    { "cuCtxGetDevice", (void *)cuCtxGetDevice },
    { "cuCtxGetApiVersion", (void *)cuCtxGetApiVersion },
    { "cuCtxSynchronize", (void *)cuCtxSynchronize },
    { "cuMemGetInfo", (void *)cuMemGetInfo_v2 },
    { "cuMemGetInfo_v2", (void *)cuMemGetInfo_v2 },
    { "cuMemAlloc", (void *)cuMemAlloc_v2 },
    { "cuMemAlloc_v2", (void *)cuMemAlloc_v2 },
    { "cuMemFree", (void *)cuMemFree_v2 },
    { "cuMemFree_v2", (void *)cuMemFree_v2 },
    { "cuMemcpyHtoD", (void *)cuMemcpyHtoD_v2 },
    { "cuMemcpyHtoD_v2", (void *)cuMemcpyHtoD_v2 },
    { "cuMemcpyDtoH", (void *)cuMemcpyDtoH_v2 },
    { "cuMemcpyDtoH_v2", (void *)cuMemcpyDtoH_v2 },
    { "cuMemcpyDtoD", (void *)cuMemcpyDtoD_v2 },
    { "cuMemcpyDtoD_v2", (void *)cuMemcpyDtoD_v2 },
    { "cuMemcpyHtoDAsync", (void *)cuMemcpyHtoDAsync_v2 },
    { "cuMemcpyHtoDAsync_v2", (void *)cuMemcpyHtoDAsync_v2 },
    { "cuMemcpyDtoHAsync", (void *)cuMemcpyDtoHAsync_v2 },
    { "cuMemcpyDtoHAsync_v2", (void *)cuMemcpyDtoHAsync_v2 },
    { "cuMemcpyDtoDAsync", (void *)cuMemcpyDtoDAsync_v2 },
    { "cuMemcpyDtoDAsync_v2", (void *)cuMemcpyDtoDAsync_v2 },
    { "cuMemcpyPeer", (void *)cuMemcpyPeer },
    { "cuMemcpyPeerAsync", (void *)cuMemcpyPeerAsync },
    { "cuMemsetD8", (void *)cuMemsetD8_v2 },
    { "cuMemsetD8_v2", (void *)cuMemsetD8_v2 },
    { "cuMemsetD8Async", (void *)cuMemsetD8Async },
    { "cuMemAllocHost", (void *)cuMemAllocHost_v2 },
    { "cuMemAllocHost_v2", (void *)cuMemAllocHost_v2 },
    { "cuMemFreeHost", (void *)cuMemFreeHost },
    { "cuModuleLoad", (void *)cuModuleLoad },
    { "cuModuleLoadData", (void *)cuModuleLoadData },
    { "cuModuleLoadDataEx", (void *)cuModuleLoadDataEx },
    { "cuModuleLoadFatBinary", (void *)cuModuleLoadFatBinary },
    { "cuModuleUnload", (void *)cuModuleUnload },
    { "cuModuleGetFunction", (void *)cuModuleGetFunction },
    { "cuLaunchKernel", (void *)cuLaunchKernel },
    { "cuStreamCreate", (void *)cuStreamCreate },
    { "cuStreamDestroy", (void *)cuStreamDestroy_v2 },
    { "cuStreamDestroy_v2", (void *)cuStreamDestroy_v2 },
    { "cuStreamSynchronize", (void *)cuStreamSynchronize },
    { "cuStreamQuery", (void *)cuStreamQuery },
    { "cuEventCreate", (void *)cuEventCreate },
    { "cuEventDestroy", (void *)cuEventDestroy_v2 },
    { "cuEventDestroy_v2", (void *)cuEventDestroy_v2 },
    { "cuEventRecord", (void *)cuEventRecord },
    { "cuEventSynchronize", (void *)cuEventSynchronize },
    { "cuEventQuery", (void *)cuEventQuery },
    { "cuEventElapsedTime", (void *)cuEventElapsedTime },
    { "cuDeviceCanAccessPeer", (void *)cuDeviceCanAccessPeer },
    { "cuCtxEnablePeerAccess", (void *)cuCtxEnablePeerAccess },
    { "cuCtxDisablePeerAccess", (void *)cuCtxDisablePeerAccess },
    { "cuStreamWaitValue64", (void *)cuStreamWaitValue64 },
    { "cuStreamWaitValue64_v2", (void *)cuStreamWaitValue64_v2 },
    { "cuStreamWriteValue64", (void *)cuStreamWriteValue64 },
    { "cuStreamWriteValue64_v2", (void *)cuStreamWriteValue64_v2 },
    { "cuStreamAddCallback", (void *)cuStreamAddCallback },
    { "cuFuncGetModule", (void *)cuFuncGetModule },
    { "cuFuncIsLoaded", (void *)cuFuncIsLoaded },
    { "cuFuncLoad", (void *)cuFuncLoad },
    { "cuFuncGetParamCount", (void *)cuFuncGetParamCount },
    { "cuFuncGetParamInfo", (void *)cuFuncGetParamInfo },
    { "cuKernelGetParamCount", (void *)cuKernelGetParamCount },
    { "cuKernelGetParamInfo", (void *)cuKernelGetParamInfo },
    { "cuLibraryGetKernelCount", (void *)cuLibraryGetKernelCount },
    { "cuLibraryEnumerateKernels", (void *)cuLibraryEnumerateKernels },
    { "cuLibraryLoadFromFile", (void *)cuLibraryLoadFromFile },
    { "cuMemcpy2DUnaligned", (void *)cuMemcpy2DUnaligned },
    { "cuMemcpy2DUnaligned_v2", (void *)cuMemcpy2DUnaligned_v2 },
    { "cuMemsetD2D8", (void *)cuMemsetD2D8 },
    { "cuMemsetD2D8_v2", (void *)cuMemsetD2D8_v2 },
    { "cuMemsetD2D8Async", (void *)cuMemsetD2D8Async },
    { "cuMemsetD2D16", (void *)cuMemsetD2D16 },
    { "cuMemsetD2D16_v2", (void *)cuMemsetD2D16_v2 },
    { "cuMemsetD2D16Async", (void *)cuMemsetD2D16Async },
    { "cuMemsetD2D32", (void *)cuMemsetD2D32 },
    { "cuMemsetD2D32_v2", (void *)cuMemsetD2D32_v2 },
    { "cuMemsetD2D32Async", (void *)cuMemsetD2D32Async },
    { "cuMemcpy3D", (void *)cuMemcpy3D },
    { "cuMemcpy3D_v2", (void *)cuMemcpy3D_v2 },
    { "cuMemcpy3DAsync", (void *)cuMemcpy3DAsync },
    { "cuMemcpy3DAsync_v2", (void *)cuMemcpy3DAsync_v2 },
    { "cuCtxGetId", (void *)cuCtxGetId },
    { "cuCtxRecordEvent", (void *)cuCtxRecordEvent },
    { "cuCtxWaitEvent", (void *)cuCtxWaitEvent },
    { "cuDeviceGetGraphMemAttribute", (void *)cuDeviceGetGraphMemAttribute },
    { "cuDeviceSetGraphMemAttribute", (void *)cuDeviceSetGraphMemAttribute },
    { "cuDeviceGraphMemTrim", (void *)cuDeviceGraphMemTrim },
    { "cuGraphAddDependencies", (void *)cuGraphAddDependencies },
    { "cuGraphAddDependencies_v2", (void *)cuGraphAddDependencies_v2 },
    { "cuGraphRemoveDependencies", (void *)cuGraphRemoveDependencies },
    { "cuGraphRemoveDependencies_v2", (void *)cuGraphRemoveDependencies_v2 },
    { "cuGraphGetEdges", (void *)cuGraphGetEdges },
    { "cuGraphGetEdges_v2", (void *)cuGraphGetEdges_v2 },
    { "cuGraphGetRootNodes", (void *)cuGraphGetRootNodes },
    { "cuGraphNodeGetDependencies", (void *)cuGraphNodeGetDependencies },
    { "cuGraphNodeGetDependencies_v2", (void *)cuGraphNodeGetDependencies_v2 },
    { "cuGraphNodeGetDependentNodes", (void *)cuGraphNodeGetDependentNodes },
    { "cuGraphNodeGetDependentNodes_v2", (void *)cuGraphNodeGetDependentNodes_v2 },
    { "cuGraphUpload", (void *)cuGraphUpload },
    { "cuGraphInstantiateWithParams", (void *)cuGraphInstantiateWithParams },
    { "cuGraphExecGetFlags", (void *)cuGraphExecGetFlags },
    { "cuGraphNodeSetEnabled", (void *)cuGraphNodeSetEnabled },
    { "cuGraphNodeGetEnabled", (void *)cuGraphNodeGetEnabled },
    { "cuGraphDestroyNode", (void *)cuGraphDestroyNode },
    { "cuGraphAddMemcpyNode", (void *)cuGraphAddMemcpyNode },
    { "cuGraphAddMemsetNode", (void *)cuGraphAddMemsetNode },
    { "cuGraphAddEventRecordNode", (void *)cuGraphAddEventRecordNode },
    { "cuGraphAddEventWaitNode", (void *)cuGraphAddEventWaitNode },
    { "cuGraphAddKernelNode_v2", (void *)cuGraphAddKernelNode_v2 },
    { "cuGraphClone", (void *)cuGraphClone },
    { "cuGraphNodeFindInClone", (void *)cuGraphNodeFindInClone },
    { "cuGraphAddChildGraphNode", (void *)cuGraphAddChildGraphNode },
    { "cuGraphChildGraphNodeGetGraph", (void *)cuGraphChildGraphNodeGetGraph },
    { "cuGraphExecChildGraphNodeSetParams", (void *)cuGraphExecChildGraphNodeSetParams },
    { "cuGraphMemcpyNodeGetParams", (void *)cuGraphMemcpyNodeGetParams },
    { "cuGraphMemcpyNodeSetParams", (void *)cuGraphMemcpyNodeSetParams },
    { "cuGraphExecMemcpyNodeSetParams", (void *)cuGraphExecMemcpyNodeSetParams },
    { "cuGraphMemsetNodeGetParams", (void *)cuGraphMemsetNodeGetParams },
    { "cuGraphMemsetNodeSetParams", (void *)cuGraphMemsetNodeSetParams },
    { "cuGraphExecMemsetNodeSetParams", (void *)cuGraphExecMemsetNodeSetParams },
    { "cuGraphHostNodeGetParams", (void *)cuGraphHostNodeGetParams },
    { "cuGraphHostNodeSetParams", (void *)cuGraphHostNodeSetParams },
    { "cuGraphExecHostNodeSetParams", (void *)cuGraphExecHostNodeSetParams },
    { "cuGraphEventRecordNodeGetEvent", (void *)cuGraphEventRecordNodeGetEvent },
    { "cuGraphEventRecordNodeSetEvent", (void *)cuGraphEventRecordNodeSetEvent },
    { "cuGraphExecEventRecordNodeSetEvent", (void *)cuGraphExecEventRecordNodeSetEvent },
    { "cuGraphEventWaitNodeGetEvent", (void *)cuGraphEventWaitNodeGetEvent },
    { "cuGraphEventWaitNodeSetEvent", (void *)cuGraphEventWaitNodeSetEvent },
    { "cuGraphExecEventWaitNodeSetEvent", (void *)cuGraphExecEventWaitNodeSetEvent },
    { "cuGraphAddMemAllocNode", (void *)cuGraphAddMemAllocNode },
    { "cuGraphMemAllocNodeGetParams", (void *)cuGraphMemAllocNodeGetParams },
    { "cuGraphAddMemFreeNode", (void *)cuGraphAddMemFreeNode },
    { "cuGraphMemFreeNodeGetParams", (void *)cuGraphMemFreeNodeGetParams },
    { "cuGraphAddNode", (void *)cuGraphAddNode },
        { "cuGraphAddNode_v2", (void *)cuGraphAddNode_v2 },
    { "cuGraphConditionalHandleCreate", (void *)cuGraphConditionalHandleCreate },
    { "cuGraphNodeSetParams", (void *)cuGraphNodeSetParams },
    { "cuGraphExecNodeSetParams", (void *)cuGraphExecNodeSetParams },
    { "cuStreamBeginCaptureToGraph", (void *)cuStreamBeginCaptureToGraph },
    { "cuStreamGetCaptureInfo_v3", (void *)cuStreamGetCaptureInfo_v3 },
    { "cuStreamUpdateCaptureDependencies", (void *)cuStreamUpdateCaptureDependencies },
    { "cuStreamUpdateCaptureDependencies_v2", (void *)cuStreamUpdateCaptureDependencies_v2 },
    { "cuOccupancyMaxPotentialBlockSize", (void *)cuOccupancyMaxPotentialBlockSize },
    { "cuOccupancyMaxPotentialBlockSizeWithFlags", (void *)cuOccupancyMaxPotentialBlockSizeWithFlags },
    { "cuOccupancyMaxPotentialClusterSize", (void *)cuOccupancyMaxPotentialClusterSize },
    { "cuOccupancyMaxActiveClusters", (void *)cuOccupancyMaxActiveClusters },
    { "cuMemAllocManaged", (void *)cuMemAllocManaged },
    { "cuMemAdvise", (void *)cuMemAdvise },
    { "cuMemAdvise_v2", (void *)cuMemAdvise_v2 },
    { "cuMemPrefetchAsync_v2", (void *)cuMemPrefetchAsync_v2 },
    { "cuMemRangeGetAttribute", (void *)cuMemRangeGetAttribute },
    { "cuMemRangeGetAttributes", (void *)cuMemRangeGetAttributes },
    { "cuMemcpyBatchAsync", (void *)cuMemcpyBatchAsync },
    { "cuMemcpy3DBatchAsync_v2", (void *)cuMemcpy3DBatchAsync_v2 },
    { "cuMemcpy3DBatchAsync", (void *)cuMemcpy3DBatchAsync },
    { "cuMemcpy3DPeer", (void *)cuMemcpy3DPeer },
    { "cuMemcpy3DPeerAsync", (void *)cuMemcpy3DPeerAsync },
    { "cuEventElapsedTime_v2", (void *)cuEventElapsedTime_v2 },
    { "cuMemAllocPitch_v2", (void *)cuMemAllocPitch_v2 },
    { "cuCtxCreate_v3", (void *)cuCtxCreate_v3 },
    { "cuCtxSetFlags", (void *)cuCtxSetFlags },
    { "cuPointerSetAttribute", (void *)cuPointerSetAttribute },
    { "cuLibraryGetManaged", (void *)cuLibraryGetManaged },
    { "cuLinkCreate", (void *)cuLinkCreate },
    { "cuLinkAddData", (void *)cuLinkAddData },
    { "cuLinkAddFile", (void *)cuLinkAddFile },
    { "cuTexObjectCreate", (void *)cuTexObjectCreate },
    { "cuTexObjectDestroy", (void *)cuTexObjectDestroy },
    { "cuTexObjectGetResourceDesc", (void *)cuTexObjectGetResourceDesc },
    { "cuTexObjectGetTextureDesc", (void *)cuTexObjectGetTextureDesc },
    { "cuTexObjectGetResourceViewDesc", (void *)cuTexObjectGetResourceViewDesc },
    { "cuArrayCreate", (void *)cuArrayCreate_v2 },
    { "cuArrayCreate_v2", (void *)cuArrayCreate_v2 },
    { "cuArray3DCreate", (void *)cuArray3DCreate_v2 },
    { "cuArray3DCreate_v2", (void *)cuArray3DCreate_v2 },
    { "cuArrayDestroy", (void *)cuArrayDestroy },
    { "cuArrayGetDescriptor", (void *)cuArrayGetDescriptor_v2 },
    { "cuArrayGetDescriptor_v2", (void *)cuArrayGetDescriptor_v2 },
    { "cuArray3DGetDescriptor", (void *)cuArray3DGetDescriptor_v2 },
    { "cuArray3DGetDescriptor_v2", (void *)cuArray3DGetDescriptor_v2 },
    { "cuSurfObjectCreate", (void *)cuSurfObjectCreate },
    { "cuSurfObjectDestroy", (void *)cuSurfObjectDestroy },
    { "cuSurfObjectGetResourceDesc", (void *)cuSurfObjectGetResourceDesc },
    { "cuMipmappedArrayCreate", (void *)cuMipmappedArrayCreate },
    { "cuMipmappedArrayDestroy", (void *)cuMipmappedArrayDestroy },
    { "cuMipmappedArrayGetLevel", (void *)cuMipmappedArrayGetLevel },
    { "cuIpcGetMemHandle", (void *)cuIpcGetMemHandle },
    { "cuIpcOpenMemHandle", (void *)cuIpcOpenMemHandle_abi },
    { "cuIpcOpenMemHandle_v2", (void *)cuIpcOpenMemHandle_abi },
    { "cuIpcCloseMemHandle", (void *)cuIpcCloseMemHandle },
    { "cuIpcGetEventHandle", (void *)cuIpcGetEventHandle },
    { "cuIpcOpenEventHandle", (void *)cuIpcOpenEventHandle_abi },
    { "cuMemExportToShareableHandle", (void *)cuMemExportToShareableHandle },
    { "cuMemImportFromShareableHandle", (void *)cuMemImportFromShareableHandle },
    { "cuGetErrorName", (void *)cuGetErrorName },
    { "cuGetErrorString", (void *)cuGetErrorString },
    { "cuProfilerInitialize", (void *)cuProfilerInitialize },
    { "cuProfilerStart", (void *)cuProfilerStart },
    { "cuProfilerStop", (void *)cuProfilerStop },
    { NULL, NULL }
};

DLLEXPORT CUresult cuGetProcAddress(const char *symbol, void **pfn, int cudaVersion, uint64_t flags) {
    (void)flags;
    if (!symbol || !pfn) return CUDA_ERROR_INVALID_VALUE;
    /* cudaTypedefs.h: CUDA 12.3 adds the edge-data parameter. */
    if (cudaVersion >= 12030) {
        if (!strcmp(symbol, "cuGraphAddNode")) { *pfn = (void *)cuGraphAddNode_v2; return CUDA_SUCCESS; }
        if (!strcmp(symbol, "cuGraphAddKernelNode")) { *pfn = (void *)cuGraphAddKernelNode_v2; return CUDA_SUCCESS; }
        if (!strcmp(symbol, "cuGraphAddDependencies")) { *pfn = (void *)cuGraphAddDependencies_v2; return CUDA_SUCCESS; }
        if (!strcmp(symbol, "cuGraphRemoveDependencies")) { *pfn = (void *)cuGraphRemoveDependencies_v2; return CUDA_SUCCESS; }
        if (!strcmp(symbol, "cuGraphGetEdges")) { *pfn = (void *)cuGraphGetEdges_v2; return CUDA_SUCCESS; }
        if (!strcmp(symbol, "cuGraphNodeGetDependencies")) { *pfn = (void *)cuGraphNodeGetDependencies_v2; return CUDA_SUCCESS; }
        if (!strcmp(symbol, "cuGraphNodeGetDependentNodes")) { *pfn = (void *)cuGraphNodeGetDependentNodes_v2; return CUDA_SUCCESS; }
    }
    if (cudaVersion >= 11030 && (!strcmp(symbol, "cuStreamGetCaptureInfo") || !strcmp(symbol, "cuStreamGetCaptureInfo_ptsz"))) {
        *pfn = cudaVersion >= 12030 ? (void *)cuStreamGetCaptureInfo_v3 : (void *)cuStreamGetCaptureInfo_v2;
        return CUDA_SUCCESS;
    }
    if (cudaVersion >= 13000 && (!strcmp(symbol, "cuMemcpy3DBatchAsync") || !strcmp(symbol, "cuMemcpy3DBatchAsync_ptsz"))) {
        *pfn = (void *)cuMemcpy3DBatchAsync_v2;
        return CUDA_SUCCESS;
    }
    if (cudaVersion >= 12000 && strcmp(symbol, "cuGraphExecUpdate") == 0) {
        *pfn = (void *)cuGraphExecUpdate_v2;
        return CUDA_SUCCESS;
    }
    if (cudaVersion >= 12050 && strcmp(symbol, "cuStreamGetCtx") == 0) {
        *pfn = (void *)cuStreamGetCtx_v2;
        return CUDA_SUCCESS;
    }
    if (nlog_enabled() && g_after_glob) {
        fprintf(stderr, "[after] cuGetProcAddress(%s)\n", symbol);
        fflush(stderr);
    }
    for (int i = 0; g_syms[i].name; i++) {
        if (strcmp(g_syms[i].name, symbol) == 0) {
            *pfn = g_syms[i].fn;
            return CUDA_SUCCESS;
        }
    }
    size_t slen = strlen(symbol);
    if (slen > 5 && (strcmp(symbol + slen - 5, "_ptsz") == 0 || strcmp(symbol + slen - 5, "_ptds") == 0)) {
        char base[128];
        if (slen - 5 < sizeof(base)) {
            memcpy(base, symbol, slen - 5);
            base[slen - 5] = '\0';
            for (int i = 0; g_syms[i].name; i++) {
                if (strcmp(g_syms[i].name, base) == 0) {
                    *pfn = g_syms[i].fn;
                    return CUDA_SUCCESS;
                }
            }
        }
    }
    if (nlog_enabled()) {
        fprintf(stderr, "[nvcuda] MISS sym=%s ver=%d flags=0x%llx\n",
                symbol, cudaVersion, (unsigned long long)flags);
        fflush(stderr);
    }
    *pfn = NULL;
    return CUDA_ERROR_NOT_FOUND;
}
DLLEXPORT CUresult cuGetProcAddress_v2(const char *symbol, void **pfn, int cudaVersion, uint64_t flags, int *symbolStatus) {
    CUresult r = cuGetProcAddress(symbol, pfn, cudaVersion, flags);
    if (symbolStatus) *symbolStatus = (r == CUDA_SUCCESS) ? 0 : 1;
    return r;
}

#pragma comment(linker, "/EXPORT:cuIpcOpenMemHandle=cuIpcOpenMemHandle_abi")
#pragma comment(linker, "/EXPORT:cuIpcOpenMemHandle_v2=cuIpcOpenMemHandle_abi")
#pragma comment(linker, "/EXPORT:cuIpcOpenEventHandle=cuIpcOpenEventHandle_abi")
#pragma comment(linker, "/EXPORT:cuCtxCreate=cuCtxCreate_v2")
#pragma comment(linker, "/EXPORT:cuCtxDestroy=cuCtxDestroy_v2")
#pragma comment(linker, "/EXPORT:cuCtxPopCurrent=cuCtxPopCurrent_v2")
#pragma comment(linker, "/EXPORT:cuCtxPushCurrent=cuCtxPushCurrent_v2")
#pragma comment(linker, "/EXPORT:cuEventDestroy=cuEventDestroy_v2")
#pragma comment(linker, "/EXPORT:cuMemAlloc=cuMemAlloc_v2")
#pragma comment(linker, "/EXPORT:cuMemAllocHost=cuMemAllocHost_v2")
#pragma comment(linker, "/EXPORT:cuMemcpyDtoD=cuMemcpyDtoD_v2")
#pragma comment(linker, "/EXPORT:cuMemcpyDtoDAsync=cuMemcpyDtoDAsync_v2")
#pragma comment(linker, "/EXPORT:cuMemcpyDtoH=cuMemcpyDtoH_v2")
#pragma comment(linker, "/EXPORT:cuMemcpyDtoHAsync=cuMemcpyDtoHAsync_v2")
#pragma comment(linker, "/EXPORT:cuMemcpyHtoD=cuMemcpyHtoD_v2")
#pragma comment(linker, "/EXPORT:cuMemcpyHtoDAsync=cuMemcpyHtoDAsync_v2")
#pragma comment(linker, "/EXPORT:cuMemFree=cuMemFree_v2")
#pragma comment(linker, "/EXPORT:cuMemGetInfo=cuMemGetInfo_v2")
#pragma comment(linker, "/EXPORT:cuMemsetD32=cuMemsetD32_v2")
#pragma comment(linker, "/EXPORT:cuMemsetD8=cuMemsetD8_v2")
#pragma comment(linker, "/EXPORT:cuStreamDestroy=cuStreamDestroy_v2")
#pragma comment(linker, "/EXPORT:cuGLGetDevices=cuGLGetDevices_v2")
#pragma comment(linker, "/EXPORT:cuGraphicsResourceSetMapFlags=cuGraphicsResourceSetMapFlags_v2")
#pragma comment(linker, "/EXPORT:cuGraphicsResourceGetMappedPointer=cuGraphicsResourceGetMappedPointer_v2")
