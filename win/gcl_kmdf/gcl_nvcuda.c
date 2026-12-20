/*
 * gcl_nvcuda.c — Drop-in Windows CUDA Driver API (nvcuda.dll) backed directly by GCL6 KMDF (gcl_kmdf.sys).
 * Enables unmodified CUDA Driver API & statically-linked cudart applications to run on bare-metal GCL6
 * without recompilation.
 */
#include <windows.h>
#include <intrin.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "gcl6_uapi.h"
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
#define CUDA_ERROR_NOT_FOUND 500
#define CUDA_ERROR_NOT_READY 600
#define CUDA_ERROR_NOT_SUPPORTED 801
#define CUDA_ERROR_UNKNOWN 999
#define GCL_CUDA_DRIVER_VERSION 13050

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

#define GCL_MAX_DEVS 64
#define GCL_MAX_BUFS 16384
#define GCL_MAX_BATCH 64

typedef struct {
    HANDLE h;
    uint64_t hw_ready;
    uint64_t vram_bytes;
    uint64_t bar1_pa;
    uint64_t bar1_len;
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
    uint32_t nbatch;
    GCL6_LAUNCH_EX batch[GCL_MAX_BATCH];
    uint64_t batch_code_va[GCL_MAX_BATCH];
    uint64_t batch_cb2_va[GCL_MAX_BATCH];
    uint32_t batch_cb2_sz[GCL_MAX_BATCH];
    uint64_t batch_cb3_va[GCL_MAX_BATCH];
    uint32_t batch_cb3_sz[GCL_MAX_BATCH];
    uint64_t batch_cb4_va[GCL_MAX_BATCH];
    uint32_t batch_cb4_sz[GCL_MAX_BATCH];
    uint64_t peer_bar1_va[GCL_MAX_DEVS];
    uint32_t peer_bar1_bid[GCL_MAX_DEVS];
    uint64_t peer_enabled_mask;
    GCL6_UM_DOORBELL um;
    int um_ready;
    uint32_t um_last_pid;
    int um_dirty;
    int hw_pending;
    uint32_t pending_tag;
    int cache_cfg;
    int shmem_cfg;
    int limits_init;
    size_t limits[16];
    uint8_t stream_attr_apw[32];
    int stream_sync_policy;
    CRITICAL_SECTION dev_cs;
    int dev_cs_init;
    uint64_t last_gr_stream;
    int gr_multi_stream;
    int gr_all_nonblocking;
    uint32_t h2d_ring_ce2_tag[2];
    uint8_t *h2d_ring_host;
    uint64_t h2d_ring_va;
    uint32_t h2d_ring_bank;
    uint32_t h2d_ring_off;
    int h2d_ring_tried;
    uint32_t w32_cnt;
    uint64_t w32_va[128];
    uint32_t w32_val[128];
    uint32_t d2d_q_cnt;
    uint32_t d2d_q_bid;
    struct { uint64_t src_va, dst_va; uint32_t len, pad; } d2d_q[512];
    char last_kern[128];
    uint32_t last_seg_count;
    uint32_t last_seg_handle;
    char last_seg_n0[64];
    char last_seg_n1[64];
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
} gcl_drv_buf;

typedef struct {
    uint64_t hash;
    uint32_t idx; /* 1-based section index; 0 = empty */
} gcl_sh_ent;

typedef struct {
    uint64_t hash;
    void *fn;     /* gcl_drv_func* or NULL = empty */
} gcl_fn_ent;

typedef struct {
    const uint8_t *cubin;
    size_t cubin_len;
    int owns_mem;
    gcl_sh_ent *sh_ht;
    uint32_t sh_cap;
    int sh_built;
    gcl_fn_ent *fn_ht;
    uint32_t fn_cap;
    uint32_t fn_cnt;
    uint8_t *comp_buf;
    size_t comp_len;
    size_t comp_sz;
    size_t uncomp_len;
    int comp_is_zstd;
    const uint8_t *cb3;
    size_t cb3_sz;
    uint64_t cb3_va;
    int cb3_dev;
    int cb3_checked;
    uint8_t *cb4;
    size_t cb4_sz;
    uint64_t cb4_va;
    int cb4_dev;
    int cb4_checked;
    uint64_t text_bloom[2];
    const char *single_text_name;
    uint32_t text_cnt;
    uint64_t sym_bloom[2];
    uint32_t sym_checked;
    uint32_t has_syms;
} gcl_drv_mod;

typedef struct { uint16_t ord, off, sz; } gcl_kparam;

typedef struct {
    gcl_drv_mod *mod;
    char name[1024];
    const uint8_t *text, *c2;
    size_t text_sz, c2_sz;
    uint32_t prog_id;
    uint64_t code_va, cb2_va;
    uint32_t prog_id_dev[GCL_MAX_DEVS];
    uint64_t code_va_dev[GCL_MAX_DEVS];
    uint64_t cb2_va_dev[GCL_MAX_DEVS];
    uint32_t regs, shmem, lmem, param_bytes;
    int nparams;
    gcl_kparam kp[256];
    int dev;
    uint32_t max_dyn_smem;
    int smem_carveout;
    int cache_cfg;
    int shmem_cfg;
    uint32_t barriers;
} gcl_drv_func;

typedef struct {
    LARGE_INTEGER ts;
    int recorded;
    int ts_pending;
    int32_t cap_node_plus1;
    unsigned int flags;
    int dev;
    HANDLE ipc_ev;
    char ipc_name[48];
    uint64_t stream;
} gcl_drv_event;

static CRITICAL_SECTION g_cs;
static CRITICAL_SECTION g_um_cs;
static int g_cs_init = 0;
static BOOL gcl_ioctl(HANDLE h, DWORD code, void *in_b, DWORD in_sz, void *out_b, DWORD out_sz, DWORD *ret, LPOVERLAPPED ov) {
    if (g_cs_init) EnterCriticalSection(&g_um_cs);
    BOOL ok = DeviceIoControl(h, code, in_b, in_sz, out_b, out_sz, ret, ov);
    if (g_cs_init) LeaveCriticalSection(&g_um_cs);
    return ok;
}
static int g_inited = 0;
static int g_nvcuda_log = -1;
static void ensure_um_doorbell(int dev);
static inline int gcl_stream_is_nb_raw(CUstream h) {
    return ((uintptr_t)h > 4096U) && (((const uint32_t *)h)[0] == 0x5354524DU) && ((((const uint32_t *)h)[1] & 1U) != 0U);
}
static inline CUresult gcl_wait_ce2_tag(gcl_drv_dev *dc, uint32_t tag) {
    if (!tag || !dc->um_ready) return CUDA_SUCCESS;
    volatile uint32_t *ce2_sem = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x380);
    ULONGLONG t0 = GetTickCount64();
    uint32_t spins = 0U;
    while ((int32_t)(*ce2_sem - tag) < 0) {
        if ((++spins & 1023U) == 0U) {
            if (GetTickCount64() - t0 >= 3000ULL) return 719 /* CUDA_ERROR_LAUNCH_FAILED */;
            _mm_pause();
        }
    }
    return CUDA_SUCCESS;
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
static gcl_drv_buf *g_last_buf = NULL;
static gcl_drv_dev g_devs[GCL_MAX_DEVS];
static int g_ndevs = 0;
static __declspec(thread) int g_cur_dev = 0;
static __declspec(thread) int g_ctx_stack[64];
static __declspec(thread) int g_ctx_sp = 0;
static gcl_drv_buf g_bufs[GCL_MAX_BUFS];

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

static uint32_t gcl_um_smem_cfg_for_bytes(uint32_t bytes) {
    if (bytes > 167936U) return 58U;
    if (bytes > 102400U) return 42U;
    if (bytes > 65536U)  return 26U;
    if (bytes > 32768U)  return 17U;
    if (bytes > 16384U)  return 9U;
    if (bytes > 8192U)   return 5U;
    if (bytes > 0U)      return 3U;
    return 1U;
}

static uint32_t gcl_pack_launch_regs(const gcl_drv_func *fn, uint32_t smem_bytes) {
    uint32_t r = fn->regs & 0xFFU;
    uint32_t bar = fn->barriers ? fn->barriers : 1U;
    uint32_t carve = 0U;
    if (bar > 16U) bar = 16U;
    if (fn->smem_carveout >= 0) {
        int dev = (fn->dev >= 0 && fn->dev < g_ndevs) ? fn->dev : 0;
        uint32_t max_smem = (g_devs[dev].max_smem_per_sm > 0) ? (uint32_t)g_devs[dev].max_smem_per_sm : 102400U;
        uint32_t want = (fn->smem_carveout == 0) ? 0U : (uint32_t)(((uint64_t)max_smem * (uint64_t)fn->smem_carveout + 99ULL) / 100ULL);
        uint32_t align_s = (smem_bytes + 255U) & ~255U;
        if (want < align_s) want = align_s;
        if (want == 0U) carve = 1U;
        else if (want <= 8192U) carve = 2U;
        else if (want <= 16384U) carve = 3U;
        else if (want <= 32768U) carve = 4U;
        else if (want <= 65536U) carve = 5U;
        else carve = 6U;
    }
    return r | (bar << 8) | (carve << 13);
}

static uint32_t gcl_um_calc_smem_target_cfg(const gcl_drv_dev *dc, uint32_t max_smem, uint32_t smem_aligned, uint32_t regs, uint32_t bx, uint32_t by, uint32_t bz, uint32_t carve_hint) {
    uint32_t min_cfg = gcl_um_smem_cfg_for_bytes(smem_aligned);
    if (carve_hint >= 1U && carve_hint <= 6U) {
        uint32_t h;
        switch (carve_hint) {
            case 1U: h = 1U; break;
            case 2U: h = 3U; break;
            case 3U: h = 5U; break;
            case 4U: h = 9U; break;
            case 5U: h = 17U; break;
            default: h = gcl_um_smem_cfg_for_bytes(max_smem); break;
        }
        return (h >= min_cfg) ? h : min_cfg;
    }
    if (smem_aligned == 0U) return 1U;
    uint32_t max_thr = (dc->max_threads_per_sm > 0) ? (uint32_t)dc->max_threads_per_sm : 1536U;
    uint32_t max_blk = (dc->max_blocks_per_sm > 0) ? (uint32_t)dc->max_blocks_per_sm : 16U;
    uint32_t threads = (bx ? bx : 1U) * (by ? by : 1U) * (bz ? bz : 1U);
    if (!threads) threads = 1U;
    uint32_t ctas_thr = max_thr / threads;
    if (ctas_thr < 1U) ctas_thr = 1U;
    if (ctas_thr > max_blk) ctas_thr = max_blk;
    uint32_t regs_per_cta = ((regs + 7U) & ~7U) * ((threads + 31U) & ~31U);
    uint32_t ctas_reg = regs_per_cta ? (65536U / regs_per_cta) : max_blk;
    if (ctas_reg < 1U) ctas_reg = 1U;
    uint32_t max_ctas = (ctas_thr < ctas_reg) ? ctas_thr : ctas_reg;
    uint32_t want = smem_aligned * max_ctas;
    if (want > max_smem) want = max_smem;
    return gcl_um_smem_cfg_for_bytes(want);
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
    if (getenv("GCL6_W32_PROF")) {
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
    static int g_no_um_gpfifo = -1;
    if (!g_w32_init) {
        const char *fev = getenv("GCL6_W32_FLAGS");
        g_w32_flags = fev ? (uint32_t)strtoul(fev, NULL, 0) : 0x00100001U;
        g_w32_init = 1;
    }
    if (g_no_um_gpfifo < 0) g_no_um_gpfifo = getenv("GCL6_NO_UM_GPFIFO") ? 1 : 0;
    if (!g_no_um_gpfifo && dc->um_ready && dc->um.push_va != 0ULL && cnt <= 128U) {
        volatile uint32_t *um_state = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
        if (um_state[3] == dc->um.userd_sel && (um_state[4] & 1U) == 0U) {
            volatile uint32_t *sem = (volatile uint32_t *)(uintptr_t)dc->um.sem_va;
            uint64_t *ring = (uint64_t *)(uintptr_t)dc->um.ring_va;
            volatile uint32_t *gp_put = (volatile uint32_t *)(uintptr_t)(dc->um.userd_va + dc->um.gp_put_off);
            volatile uint32_t *doorbell = (volatile uint32_t *)(uintptr_t)(dc->um.doorbell_va + dc->um.doorbell_off);
            uint32_t bank = um_state[5] & 1U;
            uint32_t next_bank = bank ^ 1U;
            uint32_t wait_tag = um_state[6U + bank];
            int bank_ok = 1;
            if (wait_tag) {
                uint32_t sp = 0U;
                while ((int32_t)(*sem - wait_tag) < 0) {
                    if ((++sp & 1023U) == 0U) {
                        if (sp >= 4000000U) { bank_ok = 0; break; }
                        _mm_pause();
                    }
                }
            }
            if (bank_ok) {
                uint32_t tag = um_state[0] + 1U;
                uint32_t next_put = um_state[1] & 511U;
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
                for (uint32_t i = 0; i < cnt; i++) {
                    uint64_t va = dc->w32_va[i];
                    push[nw++] = (1U << 29) | (5U << 16) | (0U << 13) | (0x5cU >> 2);
                    push[nw++] = (uint32_t)va;
                    push[nw++] = (uint32_t)(va >> 32) & 0xFFU;
                    push[nw++] = dc->w32_val[i];
                    push[nw++] = 0U;
                    push[nw++] = (i == 0U) ? 0x00100001U : g_w32_flags;
                }
                /* Final fence release to kernel semaphore so host tracks completion & bank reuse safely */
                push[nw++] = (1U << 29) | (5U << 16) | (0U << 13) | (0x5cU >> 2);
                push[nw++] = (uint32_t)va_sem;
                push[nw++] = (uint32_t)(va_sem >> 32) & 0xFFU;
                push[nw++] = tag;
                push[nw++] = 0U;
                push[nw++] = 0x00100001U;
                uint64_t va_push = 0x8040400000ULL + (208ULL + (uint64_t)bank) * 4096ULL;
                ring[next_put] = va_push | ((uint64_t)nw << 42);
                next_put = (next_put + 1U) & 511U;
                um_state[0] = tag;
                um_state[1] = next_put;
                InterlockedOr((volatile LONG *)&um_state[4], 2); /* Ensure next GR0 kernel sees HOST-written L2/VRAM updates */
                um_state[5] = next_bank;
                um_state[6U + bank] = tag;
                um_state[8] = tag;
                _mm_sfence();
                MemoryBarrier();
                um_state[2] = 1U;
                *gp_put = next_put;
                _ReadWriteBarrier();
                *doorbell = dc->um.runlist << 16;
                dc->hw_pending = 1;
                dc->pending_tag = tag;
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                return CUDA_SUCCESS;
            }
        }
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
static CUresult flush_dev_batch(int dev) {
    if (dev < 0 || dev >= g_ndevs) return CUDA_SUCCESS;
    gcl_drv_dev *dc = &g_devs[dev];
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
    if (!getenv("GCL6_NO_UM_GPFIFO") && n <= (GCL_MAX_BATCH / 2U) && dc->um_ready &&
        dc->um.push_va != 0ULL && dc->um.push_bytes >= 8192U && dc->um.cb_bytes >= (64U * 8192U) && dc->um.qmd_bytes >= (64U * 4096U)) {
        volatile uint32_t *um_state = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
        if (um_state[3] == dc->um.userd_sel && (um_state[4] & 1U) == 0U) {
            uint64_t lmem_va = ((uint64_t)um_state[13] << 32) | (uint64_t)um_state[12];
            uint64_t lmem_tpc = ((uint64_t)um_state[15] << 32) | (uint64_t)um_state[14];
            uint32_t lmem_per_thr = um_state[16];
            uint32_t copy_regs = um_state[21];
            uint64_t copy_code_va = ((uint64_t)um_state[23] << 32) | (uint64_t)um_state[22];
            int can_um = 1;
            for (uint32_t s = 0; s < n; s++) {
                uint32_t lb = dc->batch[s].lmem_bytes;
                if (lb > 0x00fffda0U) { can_um = 0; break; }
                uint32_t lneed = lb ? ((lb + 0x240U + 31U) & ~31U) : 0U;
                int is_copy = (dc->batch[s].prog_id == 0xFFFFU);
                if ((is_copy && (copy_regs == 0U || copy_code_va == 0ULL)) ||
                    (!is_copy && dc->batch_code_va[s] == 0ULL) ||
                    (lneed != 0U && (lmem_va == 0ULL || lneed > lmem_per_thr)) ||
                    dc->batch[s].param_bytes > 4096U) {
                    if (g_um_stats) {
                        if ((is_copy && (copy_regs == 0U || copy_code_va == 0ULL)) || (!is_copy && dc->batch_code_va[s] == 0ULL)) InterlockedIncrement64(&g_st_nocode);
                        else if (lneed != 0U && (lmem_va == 0ULL || lneed > lmem_per_thr)) InterlockedIncrement64(&g_st_nolm);
                        else InterlockedIncrement64(&g_st_pb);
                    }
                    can_um = 0;
                    break;
                }
            }
            if (can_um) {
                volatile uint32_t *sem = (volatile uint32_t *)(uintptr_t)dc->um.sem_va;
                uint64_t *ring = (uint64_t *)(uintptr_t)dc->um.ring_va;
                volatile uint32_t *gp_put = (volatile uint32_t *)(uintptr_t)(dc->um.userd_va + dc->um.gp_put_off);
                volatile uint32_t *doorbell = (volatile uint32_t *)(uintptr_t)(dc->um.doorbell_va + dc->um.doorbell_off);
                uint32_t bank = um_state[5] & 1U;
                uint32_t next_bank = bank ^ 1U;
                uint32_t slot_base = bank * 32U;
                uint32_t wait_tag = um_state[6U + bank];
                int bank_ok = 1;
                if (wait_tag) {
                    uint32_t sp = 0U;
                    while ((int32_t)(*sem - wait_tag) < 0) {
                        if ((++sp & 1023U) == 0U) {
                            if (sp >= 4000000U) { if (g_um_stats) InterlockedIncrement64(&g_st_bank); bank_ok = 0; break; }
                            _mm_pause();
                        }
                    }
                }
                if (bank_ok) {
                    uint32_t ce2_pend = um_state[17];
                    uint32_t ce2_synced = um_state[18];
                    int ce2_need = (ce2_pend != 0U && (int32_t)(ce2_pend - ce2_synced) > 0);
                    int data_dirty = (InterlockedAnd((volatile LONG *)&um_state[4], ~2) & 2) != 0;
                    MemoryBarrier();
                    if (!ce2_need) {
                        ce2_pend = um_state[17];
                        ce2_synced = um_state[18];
                        ce2_need = (ce2_pend != 0U && (int32_t)(ce2_pend - ce2_synced) > 0);
                    }
                    if (ce2_need) data_dirty = 1;
                    uint32_t tag = um_state[0] + 1U;
                    uint32_t next_put = um_state[1] & 511U;
                    uint32_t cb3_bytes = um_state[9];
                    uint32_t cb4_bytes = um_state[10];
                    const uint64_t va_sem = 0x8040400000ULL + 12ULL * 4096ULL;
                    const uint64_t va_cb3 = 0xBF80410000ULL;
                    const uint64_t va_cb4 = 0xBF80420000ULL;
                    if (!tag) { tag = 1U; *sem = 0U; }

                    for (uint32_t s = 0; s < n; s++) {
                        const GCL6_LAUNCH_EX *l = &dc->batch[s];
                        uint32_t slot = slot_base + s;
                        uint64_t va_cb = 0x8040400000ULL + (16ULL + (uint64_t)slot * 2ULL) * 4096ULL;
                        uint32_t *cb = (uint32_t *)((uint8_t *)(uintptr_t)dc->um.cb0_va + (size_t)slot * 8192U);
                        uint32_t *qmd = (uint32_t *)((uint8_t *)(uintptr_t)dc->um.qmd0_va + (size_t)slot * 4096U);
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

                        memset(cb, 0, 0x160);
                        cb[0] = l->block[0] ? l->block[0] : 1U;
                        cb[1] = l->block[1] ? l->block[1] : 1U;
                        cb[2] = l->block[2] ? l->block[2] : 1U;
                        cb[3] = l->grid[0] ? l->grid[0] : 1U;
                        cb[4] = l->grid[1] ? l->grid[1] : 1U;
                        cb[5] = l->grid[2] ? l->grid[2] : 1U;
                        cb[6] = 0xfe000000U; cb[7] = 0U;
                        cb[8] = 0xff000000U; cb[9] = 0U;
                        cb[10] = 0x00fffdc0U; cb[11] = 0U;
                        cb[16] = (uint32_t)va_cb; cb[17] = (uint32_t)(va_cb >> 32);
                        if (l->param_bytes && l->param_bytes <= 4096U) {
                            memcpy((uint8_t *)cb + 0x160, l->params, l->param_bytes);
                            uint32_t pad_end = (l->param_bytes + 255U) & ~255U;
                            if (pad_end > 4096U) pad_end = 4096U;
                            if (pad_end > l->param_bytes) memset((uint8_t *)cb + 0x160 + l->param_bytes, 0, pad_end - l->param_bytes);
                        }

                        memset(qmd, 0, 64U * sizeof(uint32_t));
                        qmd[4] = 1U << 6;
                        qmd[5] = (s == 0U) ? (data_dirty ? (0x3fU << 26) : (0x28U << 26)) : (0x08U << 26);
                        qmd[11] = ((s + 1U == n) ? (1U << 16) : 0U) | (1U << 26);
                        qmd[12] = cb[3];
                        qmd[13] = cb[4];
                        qmd[14] = cb[5];
                        if (s + 1U < n) {
                            uint64_t next_va_qmd = 0x8040400000ULL + (144ULL + (uint64_t)(slot + 1U)) * 4096ULL;
                            qmd[15] = (uint32_t)(next_va_qmd >> 8);
                            qmd[16] = 1U | (1U << 1) | (1U << 4); /* DEPENDENT_QMD0: ENABLE | SCHEDULE | PREFETCH */
                        }
                        qmd[17] = (smem_aligned & 0x3ffffU) | (smem_cfg << 18) | (max_smem_cfg << 25);
                        qmd[18] = (3U << 4) | (cb[0] << 16);
                        qmd[19] = cb[1] | (cb[2] << 16);
                        qmd[20] = 1U | (regs << 8) | (target_smem_cfg << 17);
                        qmd[23] = (barriers << 27);
                        if (s + 1U == n) {
                            qmd[24] = (uint32_t)va_sem;
                            qmd[25] = (uint32_t)(va_sem >> 32) | (1U << 19) | (1U << 23) | (1U << 30);
                            qmd[26] = tag;
                        }
                        qmd[32] = (uint32_t)va_cb;
                        qmd[33] = (uint32_t)(va_cb >> 32) | (1U << 18) | (((0x160U + 4096U) / 16U) << 19);
                        if (s_cb2_va && s_cb2_sz > 0U && s_cb2_sz <= 65536U) {
                            uint32_t c2u = (s_cb2_sz + 15U) / 16U;
                            qmd[20] |= (1U << 2);
                            qmd[36] = (uint32_t)s_cb2_va;
                            qmd[37] = (uint32_t)(s_cb2_va >> 32) | (1U << 18) | (c2u << 19);
                        }
                        {
                            uint64_t s_cb3_va = (dc->batch_cb3_va[s] && dc->batch_cb3_sz[s]) ? dc->batch_cb3_va[s] : va_cb3;
                            uint32_t s_cb3_sz = (dc->batch_cb3_va[s] && dc->batch_cb3_sz[s]) ? dc->batch_cb3_sz[s] : cb3_bytes;
                            if (s_cb3_sz > 0U && s_cb3_sz <= 65536U) {
                                uint32_t c3u = (s_cb3_sz + 15U) / 16U;
                                qmd[20] |= (1U << 3);
                                qmd[38] = (uint32_t)s_cb3_va;
                                qmd[39] = (uint32_t)(s_cb3_va >> 32) | (1U << 18) | (c3u << 19);
                            }
                        }
                        {
                            uint64_t s_cb4_va = (dc->batch_cb4_va[s] && dc->batch_cb4_sz[s]) ? dc->batch_cb4_va[s] : va_cb4;
                            uint32_t s_cb4_sz = (dc->batch_cb4_va[s] && dc->batch_cb4_sz[s]) ? dc->batch_cb4_sz[s] : cb4_bytes;
                            if (s_cb4_sz > 0U && s_cb4_sz <= 65536U) {
                                uint32_t c4u = (s_cb4_sz + 15U) / 16U;
                                qmd[20] |= (1U << 4);
                                qmd[40] = (uint32_t)s_cb4_va;
                                qmd[41] = (uint32_t)(s_cb4_va >> 32) | (1U << 18) | (c4u << 19);
                            }
                        }
                        qmd[48] = (uint32_t)s_code_va;
                        qmd[49] = (uint32_t)(s_code_va >> 32);
                        qmd[50] = l->lmem_bytes ? (((l->lmem_bytes + 0x240U + 31U) & ~31U) & 0x00ffffffU) : 0U;
                        qmd[51] = 0x86U << 24;
                    }

                    uint64_t va_qmd_head = 0x8040400000ULL + (144ULL + (uint64_t)slot_base) * 4096ULL;
                    uint32_t *push = (uint32_t *)((uint8_t *)(uintptr_t)dc->um.push_va + (size_t)bank * 4096U);
                    uint32_t nw = 0U;
                    if (ce2_need) {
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
                        if (!ce2_synced || (int32_t)(ce2_pend - ce2_synced) > 0) um_state[18] = ce2_pend;
                    }
                    push[nw++] = (1U << 29) | (1U << 16) | (1U << 13) | (0x000U >> 2);
                    push[nw++] = um_state[20] ? um_state[20] : 0xc7c0U;
                    push[nw++] = (1U << 29) | (2U << 16) | (1U << 13) | (0x2a0U >> 2);
                    push[nw++] = 0U;
                    push[nw++] = 0xfe000000U;
                    push[nw++] = (1U << 29) | (2U << 16) | (1U << 13) | (0x7b0U >> 2);
                    push[nw++] = 0U;
                    push[nw++] = 0xff000000U;
                    if (lmem_va != 0ULL) {
                        push[nw++] = (1U << 29) | (2U << 16) | (1U << 13) | (0x790U >> 2);
                        push[nw++] = (uint32_t)(lmem_va >> 32) & 0x1ffffU;
                        push[nw++] = (uint32_t)lmem_va;
                        push[nw++] = (1U << 29) | (3U << 16) | (1U << 13) | (0x2e4U >> 2);
                        push[nw++] = (uint32_t)(lmem_tpc >> 32) & 0xffU;
                        push[nw++] = (uint32_t)lmem_tpc;
                        push[nw++] = 0xffU;
                    }
                    if (um_state[24] & 1U) {
                        const uint64_t va_tsc = 0xBF80448000ULL;
                        const uint64_t va_tic = 0xBF80440000ULL;
                        push[nw++] = (1U << 29) | (3U << 16) | (1U << 13) | (0x155cU >> 2);
                        push[nw++] = (uint32_t)(va_tsc >> 32);
                        push[nw++] = (uint32_t)va_tsc;
                        push[nw++] = 255U;
                        push[nw++] = (1U << 29) | (3U << 16) | (1U << 13) | (0x1574U >> 2);
                        push[nw++] = (uint32_t)(va_tic >> 32);
                        push[nw++] = (uint32_t)va_tic;
                        push[nw++] = 1023U;
                        push[nw++] = (1U << 29) | (1U << 16) | (1U << 13) | (0x0244U >> 2);
                        push[nw++] = 0U;
                        push[nw++] = (1U << 29) | (1U << 16) | (1U << 13) | (0x1424U >> 2);
                        push[nw++] = 0U;
                    }
                    push[nw++] = (1U << 29) | (1U << 16) | (1U << 13) | (0x2b4U >> 2);
                    push[nw++] = (uint32_t)(va_qmd_head >> 8);
                    push[nw++] = (1U << 29) | (1U << 16) | (1U << 13) | (0x2c0U >> 2);
                    push[nw++] = 3U;

                    uint64_t va_push = 0x8040400000ULL + (208ULL + (uint64_t)bank) * 4096ULL;
                    ring[next_put] = va_push | ((uint64_t)nw << 42);
                    next_put = (next_put + 1U) & 511U;

                    um_state[0] = tag;
                    um_state[1] = next_put;
                    um_state[5] = next_bank;
                    um_state[6U + bank] = tag;
                    um_state[8] = tag;
                    _mm_sfence();
                    MemoryBarrier();
                    um_state[2] = 1U;
                    *gp_put = next_put;
                    _ReadWriteBarrier();
                    *doorbell = dc->um.runlist << 16;
                    dc->hw_pending = 1;
                    dc->pending_tag = tag;
                    if (g_um_stats) InterlockedIncrement64(&g_st_um);
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                    return CUDA_SUCCESS;
                }
            }
        }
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
        for (uint32_t i = 0; i < n && i < 3; i++) {
            GCL6_LAUNCH_EX *it = &dc->batch[i];
            fprintf(stderr, "[nvcuda]   it[%u]: pid=%u g=%u,%u,%u b=%u,%u,%u regs=%u sh=%u pb=%u\n",
                    i, it->prog_id, it->grid[0], it->grid[1], it->grid[2],
                    it->block[0], it->block[1], it->block[2], it->regs, it->shared_bytes, it->param_bytes);
        }
        fflush(stderr);
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return CUDA_ERROR_UNKNOWN;
    }
    dc->um_dirty = 1;
    dc->hw_pending = 1;
    dc->pending_tag = (uint32_t)b.rep[3];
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
            fprintf(stderr, "[HANG %s] last_kern='%s' last_seg=(h=%u cnt=%u n0='%s' n1='%s')\n",
                    tag, g_devs[i].last_kern, g_devs[i].last_seg_handle, g_devs[i].last_seg_count,
                    g_devs[i].last_seg_n0, g_devs[i].last_seg_n1);
            break;
        }
    }
    fflush(stderr);
}

static CUresult sync_dev_hw(int dev) {
    if (dev < 0 || dev >= g_ndevs) return CUDA_SUCCESS;
    gcl_drv_dev *dc = &g_devs[dev];
    int use_dev_cs = dc->dev_cs_init;
    if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
    if (dc->d2d_q_cnt) { CUresult dr = flush_dev_d2d_q(dev); if (dr != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return dr; } }
    if (dc->w32_cnt) { CUresult wr = flush_dev_w32_why(dev, 1); if (wr != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return wr; } }
    if (!dc->hw_pending) {
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return CUDA_SUCCESS;
    }
    if (dc->um_ready && dc->pending_tag) {
        volatile uint32_t *sem = (volatile uint32_t *)(uintptr_t)dc->um.sem_va;
        volatile uint32_t *um_state = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
        volatile uint32_t *ce2_sem = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x380);
        uint32_t target = dc->pending_tag;
        uint32_t ce2_t = um_state[17];
        uint32_t spins = 0U;
        while ((int32_t)(*sem - target) < 0 || (ce2_t != 0U && (int32_t)(*ce2_sem - ce2_t) < 0)) {
            if ((++spins & 1023U) == 0U) {
                if (spins >= 4000000U) break;
                _mm_pause();
            }
        }
        if ((int32_t)(*sem - target) >= 0 && (ce2_t == 0U || (int32_t)(*ce2_sem - ce2_t) >= 0)) {
            dc->hw_pending = 0;
            dc->pending_tag = 0;
            dc->gr_multi_stream = 0;
            dc->gr_all_nonblocking = 1;
            dc->last_gr_stream = 0ULL;
            if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
            return CUDA_SUCCESS;
        }
    }
    dc->hw_pending = 0;
    dc->pending_tag = 0;
    dc->gr_multi_stream = 0;
    dc->gr_all_nonblocking = 1;
    dc->last_gr_stream = 0ULL;
    uint64_t r = 0;
    if (drv_req(dc->h, GCL6_OP_SYNC, 0, 0, NULL, 0, &r, NULL) != 0) {
        uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_HW_STATUS, 0, 0, 0, 0, 0, 0 }, rep[8] = { 0 };
        GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
        DWORD r2 = 0;
        if (gcl_ioctl(dc->h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &r2, NULL)) {
            fprintf(stderr, "[nvcuda] SYNC fail dev=%d ready=%llu rc=%d sem=%llu put=%u rl=%u exc=%08x st=%08x addr=%08x data=%08x last_kern='%s' last_seg=(h=%u cnt=%u)\n",
                    dev, (unsigned long long)rep[2], (int32_t)(uint32_t)rep[3],
                    (unsigned long long)rep[4], (uint32_t)rep[5], (uint32_t)(rep[5] >> 32),
                    (uint32_t)rep[6], (uint32_t)(rep[6] >> 32),
                    (uint32_t)rep[7], (uint32_t)(rep[7] >> 32),
                    dc->last_kern, dc->last_seg_handle, dc->last_seg_count);
            fflush(stderr);
            dump_hang_diag(dc->h, "SYNC");
        }
        if (drv_req(dc->h, GCL6_OP_RESET_CHANNEL, 0, 0, NULL, 0, NULL, NULL) == 0) {
            dc->um_ready = 0;
            if (!dc->dev_cs_init) { InitializeCriticalSection(&dc->dev_cs); dc->dev_cs_init = 1; }
            dc->um_dirty = 1;
        }
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return 719 /* CUDA_ERROR_LAUNCH_FAILED */;
    }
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
    for (int i = 0; i < GCL_MAX_BUFS; i++) {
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

static int ctx_to_dev(CUcontext ctx) {
    if (!ctx) return g_cur_dev;
    for (int i = 0; i < g_ndevs; i++) {
        if (ctx == &g_devs[i].ctx_marker || (g_et_primary_ctx[i] && ctx == g_et_primary_ctx[i])) return i;
    }
    return g_cur_dev;
}

static gcl_drv_buf *find_buf_cur_first(uint64_t va, uint64_t *off) {
    gcl_drv_buf *b = find_buf_dev(va, g_cur_dev, off);
    return b ? b : find_buf_dev(va, -1, off);
}

static int gcl_lz4_decompress(const uint8_t *src, size_t src_len, uint8_t *dst, size_t dst_len) {
    const uint8_t *ip = src, *iend = src + src_len;
    uint8_t *op = dst, *oend = dst + dst_len;
    while (ip < iend) {
        uint8_t tok = *ip++;
        size_t lit = tok >> 4;
        if (lit == 15) {
            uint8_t b;
            do { if (ip >= iend) return -1; b = *ip++; lit += b; } while (b == 255);
        }
        if ((size_t)(iend - ip) < lit || (size_t)(oend - op) < lit) return -1;
        if (lit) {
            if (lit <= 16 && (size_t)(iend - ip) >= 16 && (size_t)(oend - op) >= 16) {
                memcpy(op, ip, 16);
            } else {
                memcpy(op, ip, lit);
            }
            ip += lit; op += lit;
        }
        if (op == oend || ip >= iend) break;
        if ((size_t)(iend - ip) < 2) return -1;
        uint32_t off = (uint32_t)ip[0] | ((uint32_t)ip[1] << 8);
        ip += 2;
        if (off == 0 || off > (size_t)(op - dst)) return -1;
        size_t mlen = (tok & 0x0fU) + 4U;
        if ((tok & 0x0fU) == 15U) {
            uint8_t b;
            do { if (ip >= iend) return -1; b = *ip++; mlen += b; } while (b == 255);
        }
        if ((size_t)(oend - op) < mlen) return -1;
        uint8_t *ref = op - off;
        if (off >= mlen) {
            memcpy(op, ref, mlen);
            op += mlen;
        } else if (off >= 8) {
            size_t rem = mlen;
            while (rem >= 8) {
                memcpy(op, ref, 8);
                op += 8; ref += 8; rem -= 8;
            }
            while (rem--) *op++ = *ref++;
        } else if (off == 1) {
            memset(op, *ref, mlen);
            op += mlen;
        } else {
            uint8_t *end_m = op + mlen;
            while (op < end_m) *op++ = *ref++;
        }
    }
    return op == oend ? 0 : -1;
}

static void mod_ensure_cubin(gcl_drv_mod *m) {
    if (!m || m->cubin || !m->comp_buf || !m->uncomp_len) return;
    uint8_t *dec = (uint8_t *)malloc(m->uncomp_len);
    if (!dec) return;
    int ok = 0;
    if (m->comp_is_zstd) {
        size_t csz = (m->comp_sz > 0 && m->comp_sz <= m->comp_len) ? m->comp_sz : m->comp_len;
        size_t zr = ZSTD_decompress(dec, m->uncomp_len, m->comp_buf, csz);
        if (ZSTD_isError(zr)) {
            size_t fsz_z = ZSTD_findFrameCompressedSize(m->comp_buf, m->comp_len);
            if (!ZSTD_isError(fsz_z) && fsz_z <= m->comp_len) {
                zr = ZSTD_decompress(dec, m->uncomp_len, m->comp_buf, fsz_z);
            }
        }
        if (!ZSTD_isError(zr) && zr == m->uncomp_len && memcmp(dec, "\x7f""ELF", 4) == 0) ok = 1;
    } else {
        if (gcl_lz4_decompress(m->comp_buf, m->comp_len, dec, m->uncomp_len) == 0 &&
            memcmp(dec, "\x7f""ELF", 4) == 0) ok = 1;
        else if (m->comp_sz > 0 && m->comp_sz < m->comp_len &&
            gcl_lz4_decompress(m->comp_buf, m->comp_sz, dec, m->uncomp_len) == 0 &&
            memcmp(dec, "\x7f""ELF", 4) == 0) ok = 1;
    }
    if (ok) {
        m->cubin = dec;
        m->cubin_len = m->uncomp_len;
        m->owns_mem = 1;
    } else {
        free(dec);
    }
    free(m->comp_buf);
    m->comp_buf = NULL;
}

static const uint8_t *extract_cubin_from_fatbin(const uint8_t *fb, size_t *out_len, int *out_owned) {
    *out_owned = 0;
    if (!fb) return NULL;
    if (*(const uint32_t *)fb == 0x466243b1U) {
        fb = *(const uint8_t *const *)(fb + 8);
        if (!fb) return NULL;
    }
    if (memcmp(fb, "\x7f""ELF", 4) == 0) {
        return fb;
    }
    if (*(const uint32_t *)fb != 0xba55ed50U) {
        if (nlog_enabled()) {
            const uint32_t *w = (const uint32_t *)fb;
            fprintf(stderr, "[nvcuda] fatbin bad magic: %08x %08x %08x %08x\n", w[0], w[1], w[2], w[3]);
            fflush(stderr);
        }
        return NULL;
    }
    uint16_t hsz = *(const uint16_t *)(fb + 6);
    uint64_t fsz = *(const uint64_t *)(fb + 8);
    const uint8_t *cur = fb + hsz, *end = cur + fsz;
    const uint8_t *best = NULL;
    uint32_t best_ehsz = 0, best_sm = 0;
    size_t best_psz = 0, best_comp_sz = 0, best_uncomp = 0;
    while (cur + 64 <= end) {
        uint16_t kind = *(const uint16_t *)cur;
        uint32_t ehsz = *(const uint32_t *)(cur + 4);
        uint64_t psz = *(const uint64_t *)(cur + 8);
        if (!ehsz) break;
        if (kind == 2 && cur + ehsz + psz <= end && psz >= 64) {
            uint32_t comp_sz = *(const uint32_t *)(cur + 16);
            uint32_t arch = *(const uint32_t *)(cur + 28);
            uint64_t uncomp = *(const uint64_t *)(cur + 56);
            if (arch <= 86U && arch >= best_sm) {
                best_sm = arch; best = cur; best_ehsz = ehsz;
                best_psz = (size_t)psz; best_comp_sz = (size_t)comp_sz; best_uncomp = (size_t)uncomp;
            }
        }
        cur += ehsz + psz;
    }
    if (!best) {
        if (nlog_enabled()) {
            fprintf(stderr, "[nvcuda] fatbin no sm<=86 cubin (fsz=%llu hsz=%u)\n", (unsigned long long)fsz, hsz);
            fflush(stderr);
        }
        return NULL;
    }
    const uint8_t *payload = best + best_ehsz;
    if (best_uncomp > 0 && memcmp(payload, "\x7f""ELF", 4) != 0) {
        uint8_t *dec = (uint8_t *)malloc(best_uncomp);
        if (!dec) return NULL;
        if (best_psz >= 4 && payload[0] == 0x28 && payload[1] == 0xB5 &&
            payload[2] == 0x2F && payload[3] == 0xFD) {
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
                        best_sm, best_psz, csz, best_uncomp, zr);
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
            fprintf(stderr, "[nvcuda] fatbin lz4 fail arch=%u psz=%zu uncomp=%zu\n", best_sm, best_psz, best_uncomp);
            fflush(stderr);
        }
        free(dec);
        return NULL;
    }
    if (memcmp(payload, "\x7f""ELF", 4) == 0) {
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
DLLEXPORT int gclQueryPciIds(int dev, uint32_t *pciDeviceId, uint32_t *pciSubsysId) {
    if (dev < 0 || dev >= g_ndevs) return -1;
    if (pciDeviceId) *pciDeviceId = g_devs[dev].pci_id;
    if (pciSubsysId) *pciSubsysId = 0U;
    return 0;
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
        if (getenv("GCL6_AFTER_LOG")) g_after_glob = 1;
        const char *noboot = getenv("GCL6_NO_HW_BOOT");
        for (int i = 0; i < GCL_MAX_DEVS; i++) {
            char path[32];
            snprintf(path, sizeof(path), "\\\\.\\GclKmdf%d", i);
            HANDLE h = CreateFileA(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
            if (h == INVALID_HANDLE_VALUE && i == 0) {
                h = CreateFileA("\\\\.\\GclKmdf", GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
            }
            if (h == INVALID_HANDLE_VALUE) break;
            gcl_drv_dev *dc = &g_devs[g_ndevs];
            memset(dc, 0, sizeof(*dc));
            dc->h = h;
            drv_req(h, GCL6_OP_INIT, 65536, 0, NULL, 0, NULL, NULL);
            if (!noboot || noboot[0] != '1') {
                uint64_t boot_rep[8] = { 0 };
                uint64_t boot_hdr[8] = { GCL6_MAGIC, GCL6_OP_HW_BOOT, 0, 0, 0, 0, 0, 0 };
                GCL6_REQ_PKT bpkt = { (uint64_t)(uintptr_t)boot_hdr, 64, 0, (uint64_t)(uintptr_t)boot_rep, 64, 0, 0, 0, 0 };
                DWORD br = 0;
                gcl_ioctl(h, IOCTL_GCL6_REQ, &bpkt, sizeof(bpkt), &bpkt, sizeof(bpkt), &br, NULL);
                dc->hw_ready = boot_rep[2];
                if (!dc->hw_ready) {
                    fprintf(stderr, "[nvcuda] HW_BOOT fail ready=0 stage=%u rc=%d r4=0x%llx r5=0x%llx r6=0x%llx r7=0x%llx\n",
                            (uint32_t)(boot_rep[3] >> 32), (int32_t)(uint32_t)boot_rep[3],
                            (unsigned long long)boot_rep[4], (unsigned long long)boot_rep[5],
                            (unsigned long long)boot_rep[6], (unsigned long long)boot_rep[7]);
                    fflush(stderr);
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
                if (chip == 0x170U) {
                    dc->cc_major = 8; dc->cc_minor = 0;
                    dc->max_threads_per_sm = 2048; dc->max_smem_per_sm = 167936; dc->max_smem_optin = 166912; dc->max_blocks_per_sm = 32;
                } else if (chip >= 0x172U && chip <= 0x177U) {
                    dc->cc_major = 8; dc->cc_minor = 6;
                    dc->max_threads_per_sm = 1536; dc->max_smem_per_sm = 102400; dc->max_smem_optin = 101376; dc->max_blocks_per_sm = 16;
                } else if (chip >= 0x192U && chip <= 0x197U) {
                    dc->cc_major = 8; dc->cc_minor = 9;
                    dc->max_threads_per_sm = 1536; dc->max_smem_per_sm = 102400; dc->max_smem_optin = 101376; dc->max_blocks_per_sm = 24;
                } else if (chip >= 0x180U && chip <= 0x18FU) {
                    dc->cc_major = 9; dc->cc_minor = 0;
                    dc->max_threads_per_sm = 2048; dc->max_smem_per_sm = 233472; dc->max_smem_optin = 232448; dc->max_blocks_per_sm = 32;
                } else if (chip >= 0x1B0U && chip <= 0x1BFU) {
                    dc->cc_major = 12; dc->cc_minor = 0;
                    dc->max_threads_per_sm = 1536; dc->max_smem_per_sm = 102400; dc->max_smem_optin = 101376; dc->max_blocks_per_sm = 24;
                } else if (chip >= 0x160U && chip <= 0x16FU) {
                    dc->cc_major = 7; dc->cc_minor = 5;
                    dc->max_threads_per_sm = 1024; dc->max_smem_per_sm = 65536; dc->max_smem_optin = 65536; dc->max_blocks_per_sm = 16;
                } else {
                    dc->cc_major = 8; dc->cc_minor = 6;
                    dc->max_threads_per_sm = 1536; dc->max_smem_per_sm = 102400; dc->max_smem_optin = 101376; dc->max_blocks_per_sm = 16;
                }
                /* PCI Vendor/Device table (universal fallback for any unseen GPU) */
                const char *model = NULL;
                int def_clk = 1700000, def_mclk = 9500000;
                if (vid == 0x10DEU) {
                    switch (did) {
                        case 0x2204: model = "NVIDIA GeForce RTX 3090"; def_clk = 1695000; def_mclk = 9751000; break;
                        case 0x2203: model = "NVIDIA GeForce RTX 3090 Ti"; def_clk = 1860000; def_mclk = 10501000; break;
                        case 0x2208: model = "NVIDIA GeForce RTX 3080 Ti"; def_clk = 1665000; def_mclk = 9501000; break;
                        case 0x2206: case 0x2216: model = "NVIDIA GeForce RTX 3080"; def_clk = 1710000; def_mclk = 9501000; break;
                        case 0x220A: model = "NVIDIA GeForce RTX 3080 12GB"; def_clk = 1710000; def_mclk = 9501000; break;
                        case 0x2482: model = "NVIDIA GeForce RTX 3070 Ti"; def_clk = 1770000; def_mclk = 9501000; break;
                        case 0x2484: case 0x2488: model = "NVIDIA GeForce RTX 3070"; def_clk = 1725000; def_mclk = 7000000; break;
                        case 0x2486: case 0x2489: model = "NVIDIA GeForce RTX 3060 Ti"; def_clk = 1665000; def_mclk = 7000000; break;
                        case 0x2503: case 0x2504: model = "NVIDIA GeForce RTX 3060"; def_clk = 1777000; def_mclk = 7500000; break;
                        case 0x2230: model = "NVIDIA RTX A6000"; def_clk = 1800000; def_mclk = 8000000; break;
                        case 0x2231: model = "NVIDIA RTX A5000"; def_clk = 1695000; def_mclk = 8000000; break;
                        case 0x2235: model = "NVIDIA A40"; def_clk = 1740000; def_mclk = 7250000; break;
                        case 0x20B0: case 0x20B2: model = "NVIDIA A100"; def_clk = 1410000; def_mclk = 1593000; break;
                        case 0x2684: model = "NVIDIA GeForce RTX 4090"; def_clk = 2520000; def_mclk = 10501000; break;
                        case 0x2704: model = "NVIDIA GeForce RTX 4080"; def_clk = 2505000; def_mclk = 11200000; break;
                        case 0x2702: model = "NVIDIA GeForce RTX 4080 SUPER"; def_clk = 2550000; def_mclk = 11500000; break;
                        case 0x2782: model = "NVIDIA GeForce RTX 4070 Ti"; def_clk = 2610000; def_mclk = 10501000; break;
                        case 0x2786: model = "NVIDIA GeForce RTX 4070"; def_clk = 2475000; def_mclk = 10501000; break;
                        case 0x2B85: model = "NVIDIA GeForce RTX 5090"; def_clk = 2407000; def_mclk = 14000000; break;
                        case 0x2C02: model = "NVIDIA GeForce RTX 5080"; def_clk = 2617000; def_mclk = 15000000; break;
                        case 0x1E04: case 0x1E07: model = "NVIDIA GeForce RTX 2080 Ti"; def_clk = 1545000; def_mclk = 7000000; break;
                        default: break;
                    }
                }
                if (model) snprintf(dc->dev_name, sizeof(dc->dev_name), "%s", model);
                else if (vid == 0x1002U) snprintf(dc->dev_name, sizeof(dc->dev_name), "AMD GPU (PCI %04X:%04X)", vid, did);
                else if (vid == 0x8086U) snprintf(dc->dev_name, sizeof(dc->dev_name), "Intel GPU (PCI %04X:%04X)", vid, did);
                else snprintf(dc->dev_name, sizeof(dc->dev_name), "NVIDIA GPU (PCI %04X:%04X)", vid, did);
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
            g_ndevs++;
        }
        g_inited = 1;
    }
    LeaveCriticalSection(&g_cs);
    return g_ndevs > 0 ? CUDA_SUCCESS : CUDA_ERROR_NO_DEVICE;
}

DLLEXPORT CUresult cuDriverGetVersion(int *driverVersion) {
    if (!driverVersion) return CUDA_ERROR_INVALID_VALUE;
    *driverVersion = GCL_CUDA_DRIVER_VERSION;
    ALOG("[after] cuDriverGetVersion -> %d\n", GCL_CUDA_DRIVER_VERSION);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetCount(int *count) {
    if (!count) return CUDA_ERROR_INVALID_VALUE;
    if (!g_inited) cuInit(0);
    *count = g_ndevs;
    NLOG("[nvcuda] cuDeviceGetCount -> %d\n", *count);
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuDeviceGet(CUdevice *device, int ordinal) {
    if (!device) return CUDA_ERROR_INVALID_VALUE;
    if (!g_inited) cuInit(0);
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
    if (!pi || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    ALOG("[after] cuDeviceGetAttribute(dev=%d, attr=%d)\n", dev, attrib);
    switch (attrib) {
        case 1:  *pi = 1024; break;   /* MAX_THREADS_PER_BLOCK */
        case 2:  *pi = 1024; break;   /* MAX_BLOCK_DIM_X */
        case 3:  *pi = 1024; break;   /* MAX_BLOCK_DIM_Y */
        case 4:  *pi = 64; break;     /* MAX_BLOCK_DIM_Z */
        case 5:  *pi = 0x7fffffff; break;
        case 6:  *pi = 65535; break;
        case 7:  *pi = 65535; break;
        case 8:  *pi = 49152; break;  /* MAX_SHARED_MEMORY_PER_BLOCK */
        case 9:  *pi = 65536; break;  /* TOTAL_CONSTANT_MEMORY */
        case 10: *pi = 32; break;     /* WARP_SIZE */
        case 11: *pi = 2147483647; break; /* MAX_PITCH */
        case 12: *pi = 65536; break;  /* MAX_REGISTERS_PER_BLOCK */
        case 13: *pi = g_devs[dev].clk_khz; break; /* CLOCK_RATE */
        case 14: *pi = 512; break;    /* TEXTURE_ALIGNMENT */
        case 16: *pi = g_devs[dev].sm_count; break; /* MULTIPROCESSOR_COUNT */
        case 17: *pi = 0; break;      /* KERNEL_EXEC_TIMEOUT */
        case 18: *pi = 0; break;      /* INTEGRATED */
        case 19: *pi = 1; break;      /* CAN_MAP_HOST_MEMORY */
        case 20: *pi = 0; break;      /* COMPUTE_MODE = DEFAULT */
        case 30: *pi = 1; break;      /* GPU_OVERLAP */
        case 31: *pi = 1; break;      /* CONCURRENT_KERNELS */
        case 32: *pi = 0; break;      /* ECC_ENABLED */
        case 33: *pi = (int)((g_devs[dev].bdf >> 8) & 0xff); break; /* PCI_BUS_ID */
        case 34: *pi = (int)((g_devs[dev].bdf >> 3) & 0x1f); break; /* PCI_DEVICE_ID */
        case 35: *pi = 0; break;      /* TCC_DRIVER */
        case 36: *pi = g_devs[dev].mclk_khz; break;/* MEMORY_CLOCK_RATE */
        case 37: *pi = g_devs[dev].bus_width; break;/* GLOBAL_MEMORY_BUS_WIDTH */
        case 38: *pi = g_devs[dev].l2_bytes; break;/* L2_CACHE_SIZE */
        case 39: *pi = g_devs[dev].max_threads_per_sm; break; /* MAX_THREADS_PER_MULTIPROCESSOR */
        case 40: *pi = 2; break;      /* ASYNC_ENGINE_COUNT */
        case 41: *pi = 1; break;      /* UNIFIED_ADDRESSING */
        case 43: *pi = 0; break;      /* MULTI_GPU_BOARD */
        case 47: *pi = 0; break;      /* MULTI_GPU_BOARD_GROUP_ID */
        case 50: *pi = 0; break;      /* PCI_DOMAIN_ID */
        case 75: *pi = g_devs[dev].cc_major; break; /* COMPUTE_CAPABILITY_MAJOR */
        case 76: *pi = g_devs[dev].cc_minor; break; /* COMPUTE_CAPABILITY_MINOR */
        case 78: *pi = 1; break;      /* STREAM_PRIORITIES_SUPPORTED */
        case 81: *pi = g_devs[dev].max_smem_per_sm; break; /* MAX_SHARED_MEMORY_PER_MULTIPROCESSOR */
        case 82: *pi = 65536; break;  /* MAX_REGISTERS_PER_MULTIPROCESSOR */
        case 83: *pi = 1; break;      /* MANAGED_MEMORY */
        case 84: *pi = 1; break;      /* COMPUTE_PREEMPTION_SUPPORTED */
        case 86: *pi = 0; break;      /* HOST_NATIVE_ATOMIC_SUPPORTED */
        case 88: *pi = 0; break;      /* PAGEABLE_MEMORY_ACCESS */
        case 89: *pi = 1; break;      /* CONCURRENT_MANAGED_ACCESS */
        case 91: *pi = 1; break;      /* CAN_USE_HOST_POINTER_FOR_REGISTERED_MEM */
        case 92: *pi = 1; break;      /* CAN_USE_STREAM_MEM_OPS_V1 */
        case 93: *pi = 1; break;      /* CAN_USE_64_BIT_STREAM_MEM_OPS_V1 */
        case 94: *pi = 1; break;      /* CAN_USE_STREAM_WAIT_VALUE_NOR_V1 */
        case 95: *pi = 1; break;      /* COOPERATIVE_LAUNCH */
        case 96: *pi = 1; break;      /* COOPERATIVE_MULTI_DEVICE_LAUNCH */
        case 97: *pi = g_devs[dev].max_smem_optin; break; /* MAX_SHARED_MEMORY_PER_BLOCK_OPTIN */
        case 98: *pi = 1; break;      /* CAN_FLUSH_REMOTE_WRITES */
        case 99: *pi = 1; break;      /* HOST_REGISTER_SUPPORTED */
        case 100: *pi = 49152; break; /* MAX_SHARED_MEMORY_PER_BLOCK_STATIC */
        case 101: *pi = 0; break;     /* DIRECT_MANAGED_MEM_ACCESS_FROM_HOST */
        case 102: *pi = 1; break;     /* VIRTUAL_MEMORY_MANAGEMENT_SUPPORTED */
        case 106: *pi = g_devs[dev].max_blocks_per_sm; break; /* MAX_BLOCKS_PER_MULTIPROCESSOR */
        case 108: *pi = g_devs[dev].l2_bytes / 2; break;  /* MAX_PERSISTING_L2_CACHE_SIZE */
        case 109: *pi = 134217728; break;/* MAX_ACCESS_POLICY_WINDOW_SIZE */
        case 111: *pi = 1024; break;     /* RESERVED_SHARED_MEMORY_PER_BLOCK */
        case 113: *pi = 1; break;        /* READ_ONLY_HOST_REGISTER_SUPPORTED */
        case 115: *pi = 1; break;        /* MEMORY_POOLS_SUPPORTED */
        case 122: *pi = 1; break;        /* CAN_USE_64_BIT_STREAM_MEM_OPS */
        case 123: *pi = 1; break;        /* CAN_USE_STREAM_WAIT_VALUE_NOR */
        case 125: *pi = 0; break;        /* IPC_EVENT_SUPPORTED */
        case 129: *pi = 1; break;        /* UNIFIED_FUNCTION_POINTERS */
        case 141: *pi = 0; break;        /* HOST_NUMA_VMM_SUPPORTED */
        case 145: *pi = 0; break;        /* HOST_VMM_SUPPORTED */
        case 150: *pi = 0; break;        /* MAX_OVERSIZED_SHARED_MEMORY_PER_BLOCK */
        default: *pi = 0; break;
    }
    ALOG("[after] attr(%d) -> %d\n", attrib, *pi);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetPCIBusId(char *pciBusId, int len, CUdevice dev) {
    if (!pciBusId || len <= 0 || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    uint32_t bdf = (uint32_t)g_devs[dev].bdf;
    snprintf(pciBusId, (size_t)len, "0000:%02X:%02X.%X", (bdf >> 8) & 0xff, (bdf >> 3) & 0x1f, bdf & 7);
    NLOG("[nvcuda] cuDeviceGetPCIBusId(%d) -> '%s'\n", dev, pciBusId);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetUuid(uint8_t *uuid, CUdevice dev) {
    if (!uuid || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    memset(uuid, 0, 16);
    memcpy(uuid, "GCL6WIN-", 8);
    uuid[15] = (uint8_t)dev;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetUuid_v2(uint8_t *uuid, CUdevice dev) { return cuDeviceGetUuid(uuid, dev); }
DLLEXPORT CUresult cuDevicePrimaryCtxRetain(CUcontext *pctx, CUdevice dev) {
    if (!pctx || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_DEVICE;
    void *ec = get_et_primary_ctx(dev);
    *pctx = ec ? (CUcontext)ec : (CUcontext)&g_devs[dev].ctx_marker;
    NLOG("[nvcuda] cuDevicePrimaryCtxRetain(dev=%d) -> %p\n", dev, *pctx);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDevicePrimaryCtxRelease(CUdevice dev) { (void)dev; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuDevicePrimaryCtxReset(CUdevice dev) { (void)dev; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuDevicePrimaryCtxSetFlags(CUdevice dev, unsigned int flags) { (void)dev; (void)flags; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuDevicePrimaryCtxGetState(CUdevice dev, unsigned int *flags, int *active) {
    (void)dev;
    if (flags) *flags = 0;
    if (active) *active = 1;
    return CUDA_SUCCESS;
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
DLLEXPORT CUresult cuCtxDestroy_v2(CUcontext ctx) { (void)ctx; return CUDA_SUCCESS; }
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
    CUresult r = cuCtxGetCurrent(pctx);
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
DLLEXPORT CUresult cuCtxSynchronize(void) { return flush_all_batches(); }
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
    if (limit == 6 /* CU_LIMIT_PERSISTING_L2_CACHE_SIZE */ && dc->l2_bytes > 0) {
        size_t max_p = (size_t)dc->l2_bytes / 2U;
        if (value > max_p) return CUDA_ERROR_INVALID_VALUE;
    }
    dc->limits[limit] = value;
    return CUDA_SUCCESS;
}

/* ===== Memory API ===== */
DLLEXPORT CUresult cuMemGetInfo_v2(size_t *freeB, size_t *totalB) {
    uint64_t tot = 0, fre = 0;
    if (!g_ndevs) return CUDA_ERROR_NO_DEVICE;
    if (drv_req(g_devs[g_cur_dev].h, GCL6_OP_MEM_INFO, 0, 0, NULL, 0, &tot, &fre) != 0) return CUDA_ERROR_UNKNOWN;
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
    if (dc->um_ready || !dc->hw_ready || getenv("GCL6_NO_UM_DOORBELL")) return;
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
DLLEXPORT CUresult cuMemAlloc_v2(CUdeviceptr *dptr, size_t bytesize) {
    if (!dptr || !g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    ensure_um_doorbell(g_cur_dev);
    if (!bytesize) bytesize = 16;
    size_t alloc_bytes = (bytesize + 15) & ~(size_t)15;
    uint64_t alloc_rep[8] = { 0 };
    uint64_t bid = 0, va = 0, vram_pa = 0;
    EnterCriticalSection(&g_cs);
    gcl_drv_dev *alloc_dc = &g_devs[g_cur_dev];
    HANDLE h = alloc_dc->h;
    int alloc_dev_cs = alloc_dc->dev_cs_init;
    if (alloc_dev_cs) EnterCriticalSection(&alloc_dc->dev_cs);
    if (drv_req_full(h, GCL6_OP_ALLOC_VRAM, alloc_bytes, 0, NULL, 0, alloc_rep) != 0 || !alloc_rep[2]) {
        if (alloc_dev_cs) LeaveCriticalSection(&alloc_dc->dev_cs);
        LeaveCriticalSection(&g_cs);
        NLOG("[nvcuda] cuMemAlloc(%zu) FAILED bid=%llu\n",
             alloc_bytes, (unsigned long long)alloc_rep[2]);
        return CUDA_ERROR_OUT_OF_MEMORY;
    }
    bid = alloc_rep[2];
    if (alloc_dev_cs) LeaveCriticalSection(&alloc_dc->dev_cs);
    va = alloc_rep[3];
    vram_pa = alloc_rep[4];
    if (!va && drv_req(h, GCL6_OP_BUF_VA, bid, 0, NULL, 0, &va, NULL) != 0) {
        LeaveCriticalSection(&g_cs);
        return CUDA_ERROR_OUT_OF_MEMORY;
    }
    for (int i = 0; i < GCL_MAX_BUFS; i++) {
        if (!g_bufs[i].used) {
            g_bufs[i] = (gcl_drv_buf){ (uint32_t)bid, va, alloc_bytes, g_cur_dev, 1, 0, 0, 0, 0, 0, vram_pa };
            *dptr = va;
            LeaveCriticalSection(&g_cs);
            NLOG("[nvcuda] cuMemAlloc(%zu) -> 0x%llx\n", bytesize, (unsigned long long)va);
            if (bytesize >= 1048576) MLOG("[ms] alloc %zu MiB -> 0x%llx\n", bytesize >> 20, (unsigned long long)va);
            return CUDA_SUCCESS;
        }
    }
    LeaveCriticalSection(&g_cs);
    return CUDA_ERROR_OUT_OF_MEMORY;
}
DLLEXPORT CUresult cuMemFree_v2(CUdeviceptr dptr) {
    if (!dptr) return CUDA_SUCCESS;
    EnterCriticalSection(&g_cs);
    uint64_t off = 0;
    gcl_drv_buf *b = find_buf_cur_first(dptr, &off);
    if (b && off == 0 && !b->is_vmm) {
        gcl_drv_dev *free_dc = &g_devs[b->dev];
        int free_dev_cs = free_dc->dev_cs_init;
        if (free_dev_cs) EnterCriticalSection(&free_dc->dev_cs);
        if (free_dc->nbatch) flush_dev_batch(b->dev);
        if (free_dc->hw_pending) sync_dev_hw(b->dev);
        drv_req(free_dc->h, GCL6_OP_FREE, b->id, 0, NULL, 0, NULL, NULL);
        free_dc->um_dirty = 1;
        if (free_dev_cs) LeaveCriticalSection(&free_dc->dev_cs);
        if (g_last_buf == b) g_last_buf = NULL;
        b->used = 0;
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
#define GCL_H2D_RING_BANK (1U << 20)
#define GCL_H2D_RING_TOTAL (2U * GCL_H2D_RING_BANK)
static uint64_t gcl_h2d_ring_snapshot_bank(int dev, const void *src, size_t n, uint32_t *out_bank);
static uint64_t gcl_h2d_ring_snapshot(int dev, const void *src, size_t n);
static void gcl_h2d_ring_ensure(int dev);
DLLEXPORT CUresult cuMemcpyHtoD_v2(CUdeviceptr dstDevice, const void *srcHost, size_t ByteCount) {
    watch_va_xfer("H2D", (uint64_t)dstDevice, srcHost, ByteCount);
    if (!ByteCount) return CUDA_SUCCESS;
    uint64_t off = 0;
    gcl_drv_buf *b = find_buf_cur_first(dstDevice, &off);
    if (!b) return CUDA_ERROR_INVALID_VALUE;
    ensure_um_doorbell(b->dev);
    if (!g_in_w32_fb && (ByteCount == 4 || ByteCount == 8) && (((uint64_t)dstDevice & 3ULL) == 0ULL) &&
        g_devs[b->dev].um_ready && g_devs[b->dev].um.push_va != 0ULL && !getenv("GCL6_NO_W32")) {
        gcl_drv_dev *dc = &g_devs[b->dev];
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
        CUresult wr = (dc->w32_cnt >= 128U) ? flush_dev_w32_why(b->dev, 2) : CUDA_SUCCESS;
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return wr;
    }
    if (g_devs[b->dev].nbatch) flush_dev_batch(b->dev);
    if (g_devs[b->dev].d2d_q_cnt) flush_dev_d2d_q(b->dev);
    if (g_devs[b->dev].w32_cnt) flush_dev_w32_why(b->dev, 3);
    g_devs[b->dev].um_dirty = 1;
    if (ByteCount >= 16 && (((off | ByteCount) & 15) == 0)) {
        gcl_drv_dev *dc = &g_devs[b->dev];
        uint64_t uva = (((uintptr_t)srcHost) & 15) == 0 ? find_uva_va(srcHost, ByteCount, b->dev) : 0ULL;
        int ce2_live = (dc->um_ready && ((((volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100))[19] & 1U) != 0U));
        if (!uva && ce2_live && ByteCount <= GCL_H2D_RING_BANK) gcl_h2d_ring_ensure(b->dev);
        int use_dev_cs = dc->dev_cs_init;
        if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
        if (dc->hw_pending && dc->gr_all_nonblocking && ce2_live && (uva || ByteCount <= GCL_H2D_RING_BANK)) {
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
                            fflush(stderr);
                        }
                        InterlockedIncrement64(&g_gp_h2d_uva);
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
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
    }
    __declspec(align(16)) uint8_t pad4k[4096];
    const void *src = srcHost;
    size_t send = ByteCount;
    size_t tail_rem = 0;
    uint64_t xoff = off;
    void *aligned_tmp = NULL;
    if (((off & 15) != 0) || (((uintptr_t)srcHost & 15) != 0) || ((ByteCount & 15) != 0) || ByteCount < 16) {
        size_t lead = (size_t)(off & 15);
        uint64_t aoff = off - lead;
        size_t span = lead + ByteCount;
        size_t padded = (span + 15) & ~(size_t)15;
        if (b->len >= aoff + padded) {
            xoff = aoff;
            if (padded <= sizeof(pad4k)) {
                uint8_t *dstp = pad4k;
                if (lead) {
                    GCL6_VRAM_XFER xrd = { GCL6_MAGIC, b->id, GCL6_XFER_STAGE_D2H, aoff, 16, (uint64_t)(uintptr_t)dstp, 0 };
                    DWORD rr = 0;
                    gcl_ioctl(g_devs[b->dev].h, IOCTL_GCL6_VRAM_XFER, &xrd, sizeof(xrd), &xrd, sizeof(xrd), &rr, NULL);
                }
                if (padded > span) {
                    size_t tail_off = aoff + (padded - 16);
                    GCL6_VRAM_XFER xrd = { GCL6_MAGIC, b->id, GCL6_XFER_STAGE_D2H, tail_off, 16, (uint64_t)(uintptr_t)(dstp + (padded - 16)), 0 };
                    DWORD rr = 0;
                    gcl_ioctl(g_devs[b->dev].h, IOCTL_GCL6_VRAM_XFER, &xrd, sizeof(xrd), &xrd, sizeof(xrd), &rr, NULL);
                }
                memcpy(dstp + lead, srcHost, ByteCount);
                src = dstp;
                send = padded;
            } else {
                aligned_tmp = _aligned_malloc(padded, 4096);
                if (aligned_tmp) {
                    if (lead) {
                        __declspec(align(16)) uint8_t head16[16];
                        memset(head16, 0, sizeof(head16));
                        GCL6_VRAM_XFER xrd = { GCL6_MAGIC, b->id, GCL6_XFER_STAGE_D2H, aoff, 16, (uint64_t)(uintptr_t)head16, 0 };
                        DWORD rr = 0;
                        gcl_ioctl(g_devs[b->dev].h, IOCTL_GCL6_VRAM_XFER, &xrd, sizeof(xrd), &xrd, sizeof(xrd), &rr, NULL);
                        memcpy(aligned_tmp, head16, 16);
                    }
                    if (padded > span) {
                        size_t tail_off = aoff + (padded - 16);
                        __declspec(align(16)) uint8_t tail16[16];
                        memset(tail16, 0, sizeof(tail16));
                        GCL6_VRAM_XFER xrd = { GCL6_MAGIC, b->id, GCL6_XFER_STAGE_D2H, tail_off, 16, (uint64_t)(uintptr_t)tail16, 0 };
                        DWORD rr = 0;
                        gcl_ioctl(g_devs[b->dev].h, IOCTL_GCL6_VRAM_XFER, &xrd, sizeof(xrd), &xrd, sizeof(xrd), &rr, NULL);
                        memcpy((uint8_t *)aligned_tmp + (padded - 16), tail16, 16);
                    }
                    memcpy((uint8_t *)aligned_tmp + lead, srcHost, ByteCount);
                    src = aligned_tmp;
                    send = padded;
                }
            }
        } else if (padded >= 32) {
            /* Copy 16-byte aligned prefix and preserve any trailing bytes within b->len */
            size_t pref = ByteCount & ~(size_t)15;
            size_t rem = ByteCount - pref;
            if (off + pref < b->len && rem > (size_t)(b->len - (off + pref))) rem = (size_t)(b->len - (off + pref));
            else if (off + pref >= b->len) rem = 0;
            if (pref > 0) {
                aligned_tmp = _aligned_malloc(pref, 4096);
                if (aligned_tmp) {
                    memcpy(aligned_tmp, srcHost, pref);
                    src = aligned_tmp;
                    send = pref;
                    tail_rem = rem;
                }
            }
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
    BOOL ok = gcl_ioctl(g_devs[b->dev].h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL);
    if (h2d_dev_cs) LeaveCriticalSection(&g_devs[b->dev].dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
    InterlockedIncrement64(&g_gp_h2d_mdl);
    InterlockedAdd64(&g_gp_h2d_ms, (LONG64)(GetTickCount64() - t_h2d0));
    if (getenv("GCL6_GRAPH_PROF")) {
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
        fprintf(stderr, "[nvcuda] H2D FAIL va=0x%llx off=%llu len=%zu rep=%llu dt=%llu rc=%d exc=%08x st=%08x addr=%08x data=%08x\n",
                (unsigned long long)dstDevice, (unsigned long long)off, send, (unsigned long long)xf.rep,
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
DLLEXPORT CUresult cuMemcpyDtoH_v2(void *dstHost, CUdeviceptr srcDevice, size_t ByteCount) {
    if (!ByteCount) return CUDA_SUCCESS;
    uint64_t off = 0;
    gcl_drv_buf *b = find_buf_cur_first(srcDevice, &off);
    if (!b) return CUDA_ERROR_INVALID_VALUE;
    ensure_um_doorbell(b->dev);
    if (g_devs[b->dev].nbatch) flush_dev_batch(b->dev);
    if (g_devs[b->dev].d2d_q_cnt) flush_dev_d2d_q(b->dev);
    if (g_devs[b->dev].w32_cnt) flush_dev_w32_why(b->dev, 4);
    if (ByteCount >= 16 && (((off | (uintptr_t)dstHost | ByteCount) & 15) == 0)) {
        uint64_t uva = find_uva_va(dstHost, ByteCount, b->dev);
        if (uva) {
            int d2h_dev_cs = g_devs[b->dev].dev_cs_init;
            if (d2h_dev_cs) EnterCriticalSection(&g_devs[b->dev].dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
            GCL6_VRAM_XFER xf = { GCL6_MAGIC, b->id, 5U, off, ByteCount, uva, 0 };
            DWORD ret = 0;
            BOOL ok_u = (gcl_ioctl(g_devs[b->dev].h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL) && xf.rep == ByteCount);
            if (ok_u) {
                g_devs[b->dev].hw_pending = 0;
                g_devs[b->dev].pending_tag = 0;
            }
            if (d2h_dev_cs) LeaveCriticalSection(&g_devs[b->dev].dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
            if (ok_u) return CUDA_SUCCESS;
        }
    }
    __declspec(align(16)) uint8_t pad4k[4096];
    void *dst = dstHost;
    size_t send = ByteCount;
    size_t lead = 0;
    uint64_t xoff = off;
    void *aligned_tmp = NULL;
    if (((off & 15) != 0) || (((uintptr_t)dstHost & 15) != 0) || ((ByteCount & 15) != 0) || ByteCount < 16) {
        lead = (size_t)(off & 15);
        uint64_t aoff = off - lead;
        size_t span = lead + ByteCount;
        size_t padded = (span + 15) & ~(size_t)15;
        if (b->len >= aoff + padded) {
            xoff = aoff;
            if (padded <= sizeof(pad4k)) {
                dst = pad4k;
                send = padded;
            } else {
                aligned_tmp = _aligned_malloc(padded, 4096);
                if (aligned_tmp) { dst = aligned_tmp; send = padded; }
            }
        }
    }
    GCL6_VRAM_XFER xf = { GCL6_MAGIC, b->id, GCL6_XFER_STAGE_D2H, xoff, send, (uint64_t)(uintptr_t)dst, 0 };
    DWORD ret = 0;
    ULONGLONG dt0 = getenv("GCL6_GRAPH_PROF") ? GetTickCount64() : 0;
    int d2h_dev_cs = g_devs[b->dev].dev_cs_init;
    if (d2h_dev_cs) EnterCriticalSection(&g_devs[b->dev].dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
    BOOL ok = gcl_ioctl(g_devs[b->dev].h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL);
    if (ok) { g_devs[b->dev].hw_pending = 0; g_devs[b->dev].pending_tag = 0; }
    if (d2h_dev_cs) LeaveCriticalSection(&g_devs[b->dev].dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
    InterlockedIncrement64(&g_gp_d2h_cnt);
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
        fprintf(stderr, "[nvcuda] D2H FAIL va=0x%llx off=%llu len=%zu gle=%lu\n",
                (unsigned long long)srcDevice, (unsigned long long)off, send, (unsigned long)GetLastError());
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
    uint64_t dstOff;
    uint8_t *buf;
    uint64_t dstUva;
    size_t len;
    int ok;
    volatile LONG stop;
} gcl_p2p_arg;
static uint8_t *g_p2p_stg[2] = { NULL, NULL };
static int g_p2p_pinned = 0;
static HANDLE g_p2p_go = NULL, g_p2p_done = NULL, g_p2p_th = NULL;
static gcl_p2p_arg g_p2p_arg;
DLLEXPORT CUresult cuMemHostRegister_v2(void *p, size_t bytesize, unsigned int flags);

static BOOL gcl_p2p_dev_ioctl(int dev, HANDLE h, GCL6_VRAM_XFER *xf) {
    DWORD r = 0;
    if (dev >= 0 && dev < g_ndevs && g_devs[dev].dev_cs_init) {
        EnterCriticalSection(&g_devs[dev].dev_cs);
        BOOL ok = DeviceIoControl(h, IOCTL_GCL6_VRAM_XFER, xf, sizeof(*xf), xf, sizeof(*xf), &r, NULL);
        LeaveCriticalSection(&g_devs[dev].dev_cs);
        return ok;
    }
    return gcl_ioctl(h, IOCTL_GCL6_VRAM_XFER, xf, sizeof(*xf), xf, sizeof(*xf), &r, NULL);
}

static DWORD WINAPI gcl_p2p_worker(LPVOID p) {
    gcl_p2p_arg *a = (gcl_p2p_arg *)p;
    for (;;) {
        WaitForSingleObject(g_p2p_go, INFINITE);
        if (a->stop) break;
        if (a->dstUva && a->len >= 16 && ((a->dstOff | a->len) & 15) == 0) {
            GCL6_VRAM_XFER xh = { GCL6_MAGIC, a->dstId, 6U, a->dstOff, a->len, a->dstUva, 0 };
            a->ok = (gcl_p2p_dev_ioctl(a->dstDev, a->hDst, &xh) && xh.rep == a->len) ? 1 : 0;
        } else {
            GCL6_VRAM_XFER xh = { GCL6_MAGIC, a->dstId, GCL6_XFER_STAGE_H2D, a->dstOff, a->len, (uint64_t)(uintptr_t)a->buf, 0 };
            a->ok = gcl_p2p_dev_ioctl(a->dstDev, a->hDst, &xh) ? 1 : 0;
        }
        SetEvent(g_p2p_done);
    }
    return 0;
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
    if (!g_p2p_go) g_p2p_go = CreateEventA(NULL, FALSE, FALSE, NULL);
    if (!g_p2p_done) g_p2p_done = CreateEventA(NULL, FALSE, FALSE, NULL);
    if (!g_p2p_go || !g_p2p_done) return -1;
    if (!g_p2p_th) {
        g_p2p_arg.stop = 0;
        g_p2p_th = CreateThread(NULL, 0, gcl_p2p_worker, &g_p2p_arg, 0, NULL);
        if (!g_p2p_th) return -1;
    }
    return 0;
}

static CUresult gcl_memcpy_peer_devs(CUdeviceptr dstDevice, int dstDev, CUdeviceptr srcDevice, int srcDev, size_t ByteCount) {
    if (!ByteCount) return CUDA_SUCCESS;
    uint64_t os = 0, od = 0;
    gcl_drv_buf *bs = (srcDev >= 0) ? find_buf_dev(srcDevice, srcDev, &os) : find_buf_cur_first(srcDevice, &os);
    gcl_drv_buf *bd = (dstDev >= 0) ? find_buf_dev(dstDevice, dstDev, &od) : find_buf_cur_first(dstDevice, &od);
    if (!bs || !bd) return CUDA_ERROR_INVALID_VALUE;
    if (bs->dev != bd->dev || ByteCount < 16 || (ByteCount & 15) != 0 || (srcDevice & 15) != 0 || (dstDevice & 15) != 0) {
        if (g_devs[bs->dev].nbatch) flush_dev_batch(bs->dev);
        if (bd->dev != bs->dev && g_devs[bd->dev].nbatch) flush_dev_batch(bd->dev);
    }
    if (bs->dev == bd->dev) {
        if (ByteCount >= 16 && (ByteCount & 15) == 0 && (srcDevice & 15) == 0 && (dstDevice & 15) == 0) {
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
            dc->batch_cb2_va[bidx] = 0ULL;
            dc->batch_cb2_sz[bidx] = 0U;
            dc->batch_cb3_va[bidx] = 0ULL;
            dc->batch_cb3_sz[bidx] = 0U;
            dc->batch_cb4_va[bidx] = 0ULL;
            dc->batch_cb4_sz[bidx] = 0U;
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
        if (ByteCount <= 0xFFFFFFFFULL && !getenv("GCL6_NO_D2D_Q")) {
            gcl_drv_dev *dc = &g_devs[bs->dev];
            if (dc->nbatch) { CUresult r = flush_dev_batch(bs->dev); if (r != CUDA_SUCCESS) return r; }
            if (dc->w32_cnt) { CUresult r = flush_dev_w32_why(bs->dev, 2); if (r != CUDA_SUCCESS) return r; }
            if (dc->d2d_q_cnt >= 512U) { CUresult r = flush_dev_d2d_q(bs->dev); if (r != CUDA_SUCCESS) return r; }
            dc->d2d_q_bid = bs->id;
            dc->d2d_q[dc->d2d_q_cnt].src_va = (uint64_t)srcDevice;
            dc->d2d_q[dc->d2d_q_cnt].dst_va = (uint64_t)dstDevice;
            dc->d2d_q[dc->d2d_q_cnt].len = (uint32_t)ByteCount;
            dc->d2d_q[dc->d2d_q_cnt].pad = 0U;
            dc->d2d_q_cnt++;
            if (dc->d2d_q_cnt >= 512U) return flush_dev_d2d_q(bs->dev);
            return CUDA_SUCCESS;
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
    /* Phase 5: Direct BAR1 P2P (GPUDirect) single-hop GPU-to-GPU PCIe DMA when peer BAR1 covers dst VRAM!
     * Falls back seamlessly to double-buffered host staging if BAR1 aperture is smaller (e.g. non-ReBAR) or unmappable. */
    if (!getenv("GCL6_NO_PEER_BAR1") &&
        g_devs[bd->dev].bar1_pa != 0ULL && g_devs[bd->dev].bar1_len >= (16ULL << 20) &&
        bd->vram_pa != 0ULL && (bd->vram_pa + od + ByteCount) <= g_devs[bd->dev].bar1_len) {
        gcl_drv_dev *sd = &g_devs[bs->dev];
        if (!sd->peer_bar1_va[bd->dev]) {
            uint64_t map_len = g_devs[bd->dev].bar1_len;
            if (g_devs[bd->dev].vram_bytes && map_len > g_devs[bd->dev].vram_bytes) map_len = g_devs[bd->dev].vram_bytes;
            uint64_t pva = 0ULL, pbid = 0ULL;
            if (drv_req(sd->h, GCL6_OP_MAP_PEER_BAR1, g_devs[bd->dev].bar1_pa, map_len, NULL, 0, &pva, &pbid) == 0 && pva) {
                sd->peer_bar1_va[bd->dev] = pva;
                sd->peer_bar1_bid[bd->dev] = (uint32_t)pbid;
                NLOG("[nvcuda] Direct BAR1 P2P dev%d->dev%d mapped 0x%llx (%llu MiB)\n",
                     bs->dev, bd->dev, (unsigned long long)pva, (unsigned long long)(map_len >> 20));
            }
        }
        if (sd->peer_bar1_va[bd->dev]) {
            if (g_devs[bs->dev].hw_pending) sync_dev_hw(bs->dev);
            if (g_devs[bd->dev].hw_pending) sync_dev_hw(bd->dev);
            uint64_t peer_dst_va = sd->peer_bar1_va[bd->dev] + bd->vram_pa + od;
            GCL6_VRAM_XFER xp = { GCL6_MAGIC, bs->id, 5U, os, ByteCount, peer_dst_va, 0 };
            DWORD rp = 0;
            if (gcl_ioctl(sd->h, IOCTL_GCL6_VRAM_XFER, &xp, sizeof(xp), &xp, sizeof(xp), &rp, NULL)) {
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
    if (g_devs[bs->dev].hw_pending) sync_dev_hw(bs->dev);
    if (g_devs[bd->dev].hw_pending) sync_dev_hw(bd->dev);
    if (gcl_p2p_ensure() != 0) return CUDA_ERROR_OUT_OF_MEMORY;
    CUresult rc = CUDA_SUCCESS;
    uint64_t src_uva0 = find_uva_va(g_p2p_stg[0], GCL_P2P_CHUNK, bs->dev);
    uint64_t dst_uva0 = find_uva_va(g_p2p_stg[0], GCL_P2P_CHUNK, bd->dev);
    uint64_t src_uva1 = find_uva_va(g_p2p_stg[1], GCL_P2P_CHUNK, bs->dev);
    uint64_t dst_uva1 = find_uva_va(g_p2p_stg[1], GCL_P2P_CHUNK, bd->dev);
    int use_uva = (src_uva0 && dst_uva0 && src_uva1 && dst_uva1 && ByteCount >= 16 && ((os | od | ByteCount) & 15) == 0);
    if (ByteCount <= GCL_P2P_CHUNK) {
        if (use_uva) {
            GCL6_VRAM_XFER xd = { GCL6_MAGIC, bs->id, 5U, os, ByteCount, src_uva0, 0 };
            GCL6_VRAM_XFER xh = { GCL6_MAGIC, bd->id, 6U, od, ByteCount, dst_uva0, 0 };
            if (!gcl_p2p_dev_ioctl(bs->dev, g_devs[bs->dev].h, &xd) || xd.rep != ByteCount ||
                !gcl_p2p_dev_ioctl(bd->dev, g_devs[bd->dev].h, &xh) || xh.rep != ByteCount) {
                rc = CUDA_ERROR_UNKNOWN;
            }
            return rc;
        }
        GCL6_VRAM_XFER xd = { GCL6_MAGIC, bs->id, GCL6_XFER_STAGE_D2H, os, ByteCount, (uint64_t)(uintptr_t)g_p2p_stg[0], 0 };
        GCL6_VRAM_XFER xh = { GCL6_MAGIC, bd->id, GCL6_XFER_STAGE_H2D, od, ByteCount, (uint64_t)(uintptr_t)g_p2p_stg[0], 0 };
        if (!gcl_p2p_dev_ioctl(bs->dev, g_devs[bs->dev].h, &xd) ||
            !gcl_p2p_dev_ioctl(bd->dev, g_devs[bd->dev].h, &xh)) {
            rc = CUDA_ERROR_UNKNOWN;
        }
        return rc;
    }
    size_t done = 0;
    int cur = 0, inflight = 0;
    while (done < ByteCount) {
        size_t ch = ((ByteCount - done) > GCL_P2P_CHUNK) ? GCL_P2P_CHUNK : (ByteCount - done);
        uint64_t su = cur ? src_uva1 : src_uva0;
        uint64_t du = cur ? dst_uva1 : dst_uva0;
        if (use_uva && ch >= 16 && ((os + done) & 15) == 0 && (ch & 15) == 0) {
            GCL6_VRAM_XFER xd = { GCL6_MAGIC, bs->id, 5U, os + done, ch, su, 0 };
            if (!gcl_p2p_dev_ioctl(bs->dev, g_devs[bs->dev].h, &xd) || xd.rep != ch) {
                rc = CUDA_ERROR_UNKNOWN; break;
            }
        } else {
            GCL6_VRAM_XFER xd = { GCL6_MAGIC, bs->id, GCL6_XFER_STAGE_D2H, os + done, ch, (uint64_t)(uintptr_t)g_p2p_stg[cur], 0 };
            if (!gcl_p2p_dev_ioctl(bs->dev, g_devs[bs->dev].h, &xd)) {
                rc = CUDA_ERROR_UNKNOWN; break;
            }
        }
        if (inflight) {
            WaitForSingleObject(g_p2p_done, INFINITE);
            inflight = 0;
            if (!g_p2p_arg.ok) { rc = CUDA_ERROR_UNKNOWN; break; }
        }
        g_p2p_arg.hDst = g_devs[bd->dev].h;
        g_p2p_arg.dstDev = bd->dev;
        g_p2p_arg.dstId = bd->id;
        g_p2p_arg.dstOff = od + done;
        g_p2p_arg.buf = g_p2p_stg[cur];
        g_p2p_arg.dstUva = use_uva ? du : 0ULL;
        g_p2p_arg.len = ch;
        g_p2p_arg.ok = 0;
        SetEvent(g_p2p_go);
        inflight = 1;
        done += ch;
        cur ^= 1;
    }
    if (inflight) {
        WaitForSingleObject(g_p2p_done, INFINITE);
        if (!g_p2p_arg.ok) rc = CUDA_ERROR_UNKNOWN;
    }
    return rc;
}
DLLEXPORT CUresult cuMemcpyDtoD_v2(CUdeviceptr dstDevice, CUdeviceptr srcDevice, size_t ByteCount) {
    watch_va_init();
    if (g_watch_va && ((dstDevice <= g_watch_va + 0x100 && dstDevice + ByteCount > g_watch_va - 0x100) ||
                       (srcDevice <= g_watch_va + 0x100 && srcDevice + ByteCount > g_watch_va - 0x100))) {
        fprintf(stderr, "[WVA D2D] dst=%llx src=%llx n=%zu\n", (unsigned long long)dstDevice, (unsigned long long)srcDevice, ByteCount);
        fflush(stderr);
    }
    return gcl_memcpy_peer_devs(dstDevice, g_cur_dev, srcDevice, g_cur_dev, ByteCount);
}
static __declspec(thread) int g_capturing = 0;
static void gcl_capture_push_aux(uint8_t kind, uint8_t uc, uint64_t dst, uint64_t src, size_t len, int dev, CUstream hStream);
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
                if (cuMemHostRegister_v2(mem, GCL_H2D_RING_TOTAL, 0) == CUDA_SUCCESS) {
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
static uint64_t gcl_h2d_ring_snapshot_bank(int dev, const void *src, size_t n, uint32_t *out_bank) {
    gcl_drv_dev *dc = &g_devs[dev];
    size_t aligned_n = (n + 15U) & ~(size_t)15U;
    if (out_bank) *out_bank = 0xFFFFFFFFU;
    if (aligned_n == 0U || aligned_n > GCL_H2D_RING_BANK) return 0ULL;
    gcl_h2d_ring_ensure(dev);
    int use_dev_cs = dc->dev_cs_init;
    if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
    if (!dc->h2d_ring_host || !dc->h2d_ring_va) {
        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
        return 0ULL;
    }
    if ((size_t)dc->h2d_ring_off + aligned_n > GCL_H2D_RING_BANK) {
        uint32_t next_bank = (dc->h2d_ring_bank ^ 1U) & 1U;
        if (dc->h2d_ring_ce2_tag[next_bank] != 0U && dc->um_ready) {
            if (gcl_wait_ce2_tag(dc, dc->h2d_ring_ce2_tag[next_bank]) != CUDA_SUCCESS) {
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                return 0ULL;
            }
            dc->h2d_ring_ce2_tag[next_bank] = 0U;
        }
        if (!(dc->hw_pending && dc->gr_all_nonblocking)) {
            if (dc->nbatch) {
                if (flush_dev_batch(dev) != CUDA_SUCCESS) {
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                    return 0ULL;
                }
            }
            if (dc->hw_pending) sync_dev_hw(dev);
        }
        dc->h2d_ring_bank = next_bank;
        dc->h2d_ring_off = 0U;
        if (dc->um_ready) {
            volatile uint32_t *ust = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
            InterlockedOr((volatile LONG *)&ust[4], 2); /* Invalidate L1/L2 on GPU before reusing wrapped bank */
        }
    }
    size_t rel = (size_t)dc->h2d_ring_bank * GCL_H2D_RING_BANK + (size_t)dc->h2d_ring_off;
    memcpy(dc->h2d_ring_host + rel, src, n);
    _mm_sfence();
    dc->h2d_ring_off += (uint32_t)aligned_n;
    if (out_bank) *out_bank = dc->h2d_ring_bank & 1U;
    uint64_t ret_va = dc->h2d_ring_va + (uint64_t)rel;
    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
    return ret_va;
}
static uint64_t gcl_h2d_ring_snapshot(int dev, const void *src, size_t n) {
    return gcl_h2d_ring_snapshot_bank(dev, src, n, NULL);
}

static CUresult gcl_queue_d2d_batch(int dev, uint64_t sVa, uint64_t dVa, size_t ByteCount) {
    if (!ByteCount || sVa == dVa) return CUDA_SUCCESS;
    if (dVa > UINT64_MAX - ByteCount || sVa > UINT64_MAX - ByteCount) return CUDA_ERROR_INVALID_VALUE;
    if (dVa < sVa + ByteCount && sVa < dVa + ByteCount) {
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
    dc->batch_code_va[bidx] = 0ULL;
    dc->batch_cb2_va[bidx] = 0ULL;
    dc->batch_cb2_sz[bidx] = 0U;
    dc->batch_cb3_va[bidx] = 0ULL;
    dc->batch_cb3_sz[bidx] = 0U;
    dc->batch_cb4_va[bidx] = 0ULL;
    dc->batch_cb4_sz[bidx] = 0U;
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

DLLEXPORT CUresult cuMemcpyHtoDAsync_v2(CUdeviceptr d, const void *s, size_t n, CUstream st) {
    watch_va_xfer("H2DA", (uint64_t)d, s, n);
    if (g_capturing) return gcl_capture_push_h2d_snapshot((uint64_t)d, s, n, g_cur_dev, st);
    if ((n == 4 || n == 8) && (((uint64_t)d & 3ULL) == 0ULL) && !getenv("GCL6_NO_W32")) {
        uint64_t off = 0;
        gcl_drv_buf *b = find_buf_cur_first(d, &off);
        if (b && g_devs[b->dev].um_ready && g_devs[b->dev].um.push_va != 0ULL) {
            gcl_drv_dev *dc = &g_devs[b->dev];
            int use_dev_cs = dc->dev_cs_init;
            if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
            if (dc->nbatch) { CUresult r = flush_dev_batch(b->dev); if (r != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return r; } }
            if (dc->d2d_q_cnt) { CUresult r = flush_dev_d2d_q(b->dev); if (r != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return r; } }
            uint32_t nw32 = (uint32_t)(n / 4);
            if (dc->w32_cnt + nw32 > 128U) { CUresult r = flush_dev_w32_why(b->dev, 5); if (r != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return r; } }
            for (uint32_t k = 0; k < nw32; k++) {
                uint32_t v = 0;
                memcpy(&v, (const uint8_t *)s + k * 4U, 4);
                dc->w32_va[dc->w32_cnt] = (uint64_t)d + k * 4ULL;
                dc->w32_val[dc->w32_cnt] = v;
                dc->w32_cnt++;
            }
            CUresult wr = (dc->w32_cnt >= 128U) ? flush_dev_w32_why(b->dev, 5) : CUDA_SUCCESS;
            if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
            return wr;
        }
    }
    if (n >= 16 && (((uint64_t)d | (uintptr_t)s | n) & 15) == 0 && (n / 16ULL) <= 0xFFFFFFFFULL) {
        uint64_t off = 0;
        gcl_drv_buf *b = find_buf_cur_first(d, &off);
        if (b) {
            uint64_t uva = find_uva_va(s, n, b->dev);
            if (uva) {
                /* Route large >= 64 KiB pinned UVA H2D through Hardware Copy Engine (NVC7B5) for full PCIe Gen4 speed */
                if (n >= 65536) {
                    gcl_drv_dev *dc = &g_devs[b->dev];
                    int use_dev_cs = dc->dev_cs_init;
                    if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
                    if (dc->d2d_q_cnt) flush_dev_d2d_q(b->dev);
                    if (dc->w32_cnt) flush_dev_w32_why(b->dev, 3);
                    if (dc->nbatch) flush_dev_batch(b->dev);
                    /* Same-stream, default-stream, or multi-stream pending GR0 must wait before async CE2 H2D. */
                    if (dc->hw_pending && (dc->gr_multi_stream || st == NULL || dc->last_gr_stream == 0ULL || dc->last_gr_stream == (uint64_t)(uintptr_t)st)) sync_dev_hw(b->dev);
                    GCL6_VRAM_XFER xf = { GCL6_MAGIC, b->id, 7U, off, n, uva, 0 };
                    DWORD ret = 0;
                    if (gcl_ioctl(dc->h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL) && xf.rep == n) {
                        dc->hw_pending = 1;
                        int using_ce2 = 0;
                        if (dc->um_ready) {
                            volatile uint32_t *ust = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
                            if (ust[19] & 1U) using_ce2 = 1;
                        }
                        if (!using_ce2) dc->pending_tag = (uint32_t)xf.offset;
                        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                        return CUDA_SUCCESS;
                    }
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                }
                {
                    gcl_drv_dev *dc = &g_devs[b->dev];
                    if (n <= GCL_H2D_RING_BANK) gcl_h2d_ring_ensure(b->dev);
                    int use_dev_cs = dc->dev_cs_init;
                    if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
                    int ce2_live = (dc->um_ready && ((((volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100))[19] & 1U) != 0U));
                    int diff_stream = (st != NULL && dc->last_gr_stream != 0ULL && (uint64_t)(uintptr_t)st != dc->last_gr_stream);
                    if (dc->hw_pending && ce2_live && (diff_stream || dc->gr_all_nonblocking) && n <= GCL_H2D_RING_BANK) {
                        uint32_t used_bank = 0xFFFFFFFFU;
                        uint64_t snap_va = gcl_h2d_ring_snapshot_bank(b->dev, s, n, &used_bank);
                        if (snap_va) {
                            GCL6_VRAM_XFER xf = { GCL6_MAGIC, b->id, 7U, off, n, snap_va, 0 };
                            DWORD ret = 0;
                            if (gcl_ioctl(dc->h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL) && xf.rep == n) {
                                if (used_bank < 2U) dc->h2d_ring_ce2_tag[used_bank] = (uint32_t)xf.offset;
                                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                                return CUDA_SUCCESS;
                            }
                        }
                    }
                    /* Flush prior queued ops, snapshot small (<64 KiB) async H2D into pinned UVA ring,
                     * invalidate L1/L2, and complete via zero-IOCTL UM GPFIFO. */
                    if (dc->d2d_q_cnt) { CUresult r = flush_dev_d2d_q(b->dev); if (r != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return r; } }
                    if (dc->w32_cnt) { CUresult r = flush_dev_w32_why(b->dev, 3); if (r != CUDA_SUCCESS) { if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs); return r; } }
                    uint64_t snap_va = gcl_h2d_ring_snapshot_bank(b->dev, s, n, NULL);
                    if (!snap_va) {
                        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                        return cuMemcpyHtoD_v2(d, s, n);
                    }
                    if (dc->um_ready) {
                        volatile uint32_t *ust = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
                        InterlockedOr((volatile LONG *)&ust[4], 2);
                    }
                    InterlockedIncrement64(&g_gp_h2d_batch);
                    CUresult qr = gcl_queue_d2d_batch(b->dev, snap_va, (uint64_t)d, n);
                    if (qr == CUDA_SUCCESS) {
                        qr = flush_dev_batch(b->dev);
                        if (qr == CUDA_SUCCESS) qr = sync_dev_hw(b->dev);
                    }
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                    return qr;
                }
            }
        }
    }
    return cuMemcpyHtoD_v2(d, s, n);
}
DLLEXPORT CUresult cuMemcpyDtoHAsync_v2(void *d, CUdeviceptr s, size_t n, CUstream st) {
    if (g_capturing) { gcl_capture_push_aux(2, 0, (uint64_t)(uintptr_t)d, (uint64_t)s, n, g_cur_dev, st); return CUDA_SUCCESS; }
    if (n >= 16 && (((uintptr_t)d | (uint64_t)s | n) & 15) == 0 && (n / 16ULL) <= 0xFFFFFFFFULL) {
        uint64_t off = 0;
        gcl_drv_buf *b = find_buf_cur_first(s, &off);
        if (b) {
            uint64_t uva = find_uva_va(d, n, b->dev);
            if (uva) {
                /* Route large >= 64 KiB pinned UVA D2H through Hardware Copy Engine (NVC7B5) for full PCIe Gen4 speed */
                if (n >= 65536) {
                    gcl_drv_dev *dc = &g_devs[b->dev];
                    int use_dev_cs = dc->dev_cs_init;
                    if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
                    if (dc->d2d_q_cnt) flush_dev_d2d_q(b->dev);
                    if (dc->w32_cnt) flush_dev_w32_why(b->dev, 4);
                    if (dc->nbatch) flush_dev_batch(b->dev);
                    /* Ce2 D2H must wait for prior GR0 writes even on non-default streams */
                    if (dc->hw_pending) sync_dev_hw(b->dev);
                    GCL6_VRAM_XFER xf = { GCL6_MAGIC, b->id, 8U, off, n, uva, 0 };
                    DWORD ret = 0;
                    if (gcl_ioctl(dc->h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL) && xf.rep == n) {
                        dc->hw_pending = 1;
                        int using_ce2 = 0;
                        if (dc->um_ready) {
                            volatile uint32_t *ust = (volatile uint32_t *)(uintptr_t)(dc->um.sem_va + 0x100);
                            if (ust[19] & 1U) using_ce2 = 1;
                        }
                        dc->pending_tag = using_ce2 ? 0U : (uint32_t)xf.offset;
                        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                        return CUDA_SUCCESS;
                    }
                    if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                }
                {
                    gcl_drv_dev *dc = &g_devs[b->dev];
                    if (dc->d2d_q_cnt) { CUresult r = flush_dev_d2d_q(b->dev); if (r != CUDA_SUCCESS) return r; }
                    if (dc->w32_cnt) { CUresult r = flush_dev_w32_why(b->dev, 4); if (r != CUDA_SUCCESS) return r; }
                    if (dc->nbatch) { CUresult r = flush_dev_batch(b->dev); if (r != CUDA_SUCCESS) return r; }
                }
                return gcl_queue_d2d_batch(b->dev, (uint64_t)s, uva, n);
            }
        }
    }
    return cuMemcpyDtoH_v2(d, s, n);
}
DLLEXPORT CUresult cuMemcpyDtoDAsync_v2(CUdeviceptr d, CUdeviceptr s, size_t n, CUstream st) {
    watch_va_init();
    if (g_watch_va && ((d <= g_watch_va + 0x100 && d + n > g_watch_va - 0x100) ||
                       (s <= g_watch_va + 0x100 && s + n > g_watch_va - 0x100))) {
        fprintf(stderr, "[WVA D2DA] cap=%d dst=%llx src=%llx n=%zu\n", g_capturing, (unsigned long long)d, (unsigned long long)s, n);
        fflush(stderr);
    }
    if (g_capturing) { gcl_capture_push_aux(1, 0, (uint64_t)d, (uint64_t)s, n, g_cur_dev, st); return CUDA_SUCCESS; }
    if (n >= 16 && (((uint64_t)d | (uint64_t)s | n) & 15) == 0 && (n / 16ULL) <= 0xFFFFFFFFULL) {
        uint64_t doff = 0, soff = 0;
        gcl_drv_buf *db = find_buf_cur_first(d, &doff);
        gcl_drv_buf *sb = find_buf_cur_first(s, &soff);
        if (db && sb && db->dev == sb->dev) {
            return gcl_queue_d2d_batch(db->dev, (uint64_t)s, (uint64_t)d, n);
        }
    }
    return cuMemcpyDtoD_v2(d, s, n);
}
DLLEXPORT CUresult cuMemcpyPeer(CUdeviceptr d, CUcontext dc, CUdeviceptr s, CUcontext sc, size_t n) {
    return gcl_memcpy_peer_devs(d, ctx_to_dev(dc), s, ctx_to_dev(sc), n);
}
DLLEXPORT CUresult cuMemcpyPeerAsync(CUdeviceptr d, CUcontext dc, CUdeviceptr s, CUcontext sc, size_t n, CUstream st) {
    if (g_capturing) { gcl_capture_push_aux(1, 0, (uint64_t)d, (uint64_t)s, n, ctx_to_dev(dc), st); return CUDA_SUCCESS; }
    return cuMemcpyPeer(d, dc, s, sc, n);
}
DLLEXPORT CUresult cuMemsetD8_v2(CUdeviceptr dstDevice, unsigned char uc, size_t N) {
    if (!N) return CUDA_SUCCESS;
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
DLLEXPORT CUresult cuMemsetD8Async(CUdeviceptr d, unsigned char uc, size_t N, CUstream st) {
    if (g_capturing) { gcl_capture_push_aux(4, uc, (uint64_t)d, 0, N, g_cur_dev, st); return CUDA_SUCCESS; }
    return cuMemsetD8_v2(d, uc, N);
}
DLLEXPORT CUresult cuMemHostRegister_v2(void *p, size_t bytesize, unsigned int flags);
DLLEXPORT CUresult cuMemAllocHost_v2(void **pp, size_t bytesize) {
    if (!pp) return CUDA_ERROR_INVALID_VALUE;
    size_t alloc_sz = bytesize ? ((bytesize + 4095U) & ~(size_t)4095U) : 4096U;
    *pp = _aligned_malloc(alloc_sz, 4096);
    if (*pp && bytesize > 0 && alloc_sz <= (512ULL << 20) && g_ndevs > 0) {
        (void)cuMemHostRegister_v2(*pp, alloc_sz, 0);
    }
    if (getenv("GCL6_LOG_UVA")) {
        fprintf(stderr, "[UVA-AH] sz=%zu alloc=%zu -> %p\n", bytesize, alloc_sz, *pp);
        fflush(stderr);
    }
    NLOG("[nvcuda] cuMemAllocHost(%zu) -> %p\n", bytesize, *pp);
    if (bytesize >= 1048576) MLOG("[ms] hostalloc %zu MiB -> %p\n", bytesize >> 20, *pp);
    return *pp ? CUDA_SUCCESS : CUDA_ERROR_OUT_OF_MEMORY;
}
DLLEXPORT CUresult cuMemHostUnregister(void *p);
DLLEXPORT CUresult cuMemFreeHost(void *p) {
    cuMemHostUnregister(p);
    _aligned_free(p);
    return CUDA_SUCCESS;
}

static void mod_prewarm_batch(gcl_drv_mod *m, int dev);

/* ===== Module / Function / Launch API ===== */
static int probe_lazy_fatbin(const uint8_t *fb, const uint8_t **out_pay, size_t *out_psz, size_t *out_csz, size_t *out_uncomp, int *out_zstd) {
    if (!fb) return 0;
    if (*(const uint32_t *)fb == 0x466243b1U) {
        fb = *(const uint8_t *const *)(fb + 8);
        if (!fb) return 0;
    }
    if (*(const uint32_t *)fb != 0xba55ed50U) return 0;
    uint16_t hsz = *(const uint16_t *)(fb + 6);
    uint64_t fsz = *(const uint64_t *)(fb + 8);
    const uint8_t *cur = fb + hsz, *end = cur + fsz;
    const uint8_t *best = NULL;
    uint32_t best_ehsz = 0, best_sm = 0;
    size_t best_psz = 0, best_comp_sz = 0, best_uncomp = 0;
    while (cur + 64 <= end) {
        uint16_t kind = *(const uint16_t *)cur;
        uint32_t ehsz = *(const uint32_t *)(cur + 4);
        uint64_t psz = *(const uint64_t *)(cur + 8);
        if (!ehsz) break;
        if (kind == 2 && cur + ehsz + psz <= end && psz >= 64) {
            uint32_t comp_sz = *(const uint32_t *)(cur + 16);
            uint32_t arch = *(const uint32_t *)(cur + 28);
            uint64_t uncomp = *(const uint64_t *)(cur + 56);
            if (arch <= 86U && arch >= best_sm) {
                best_sm = arch; best = cur; best_ehsz = ehsz;
                best_psz = (size_t)psz; best_comp_sz = (size_t)comp_sz; best_uncomp = (size_t)uncomp;
            }
        }
        cur += ehsz + psz;
    }
    if (!best || best_uncomp < (1U << 20)) return 0;
    const uint8_t *payload = best + best_ehsz;
    if (memcmp(payload, "\x7f""ELF", 4) == 0) return 0;
    *out_pay = payload;
    *out_psz = best_psz;
    *out_csz = best_comp_sz;
    *out_uncomp = best_uncomp;
    *out_zstd = (best_psz >= 4 && payload[0] == 0x28 && payload[1] == 0xB5 && payload[2] == 0x2F && payload[3] == 0xFD) ? 1 : 0;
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
    uint64_t h = 14695981039346656037ULL ^ seed;
    for (size_t i = 0; i < n; i++) { h ^= (uint64_t)p[i]; h *= 1099511628211ULL; }
    return h;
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
    if (!buf) return 0;
    uint32_t m = *(const uint32_t *)buf;
    if (m == 0x464c457fU || m == 0xba55ed50U || m == 0x466243b1U) return 0;
    size_t i = 0;
    while (i < max_scan && buf[i]) {
        uint8_t c = buf[i];
        if (c == ' ' || c == '\t' || c == '\r' || c == '\n') { i++; continue; }
        if (c == '/' && i + 1 < max_scan && buf[i+1] == '/') {
            while (i < max_scan && buf[i] && buf[i] != '\n') i++;
            continue;
        }
        if (c == '/' && i + 1 < max_scan && buf[i+1] == '*') {
            i += 2;
            while (i + 1 < max_scan && buf[i] && !(buf[i] == '*' && buf[i+1] == '/')) i++;
            if (i + 1 < max_scan && buf[i] == '*') i += 2;
            continue;
        }
        if (strncmp((const char *)(buf + i), ".version", 8) == 0 ||
            strncmp((const char *)(buf + i), ".target", 7) == 0) return 1;
        return 0;
    }
    return 0;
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

static uint8_t *gcl_jit_ptx_to_cubin(const char *ptx, size_t ptx_len, size_t *out_len) {
    if (!ptx || ptx_len == 0 || !out_len) return NULL;
    int sm = gcl_get_target_sm();
    uint64_t h = gcl_fnv1a64((const uint8_t *)ptx, ptx_len, (uint64_t)sm);
    EnterCriticalSection(&g_um_cs);
    for (int i = 0; i < 64; i++) {
        if (g_ptx_cache[i].cubin && g_ptx_cache[i].hash == h && g_ptx_cache[i].sm == sm) {
            uint8_t *cp = (uint8_t *)malloc(g_ptx_cache[i].len);
            if (cp) {
                memcpy(cp, g_ptx_cache[i].cubin, g_ptx_cache[i].len);
                *out_len = g_ptx_cache[i].len;
            }
            LeaveCriticalSection(&g_um_cs);
            return cp;
        }
    }
    LeaveCriticalSection(&g_um_cs);

    const char *ptxas = gcl_find_ptxas();
    if (!ptxas) return NULL;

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

    if (cubin && clen > 0) {
        EnterCriticalSection(&g_um_cs);
        int slot = g_ptx_cache_next % 64;
        g_ptx_cache_next++;
        free(g_ptx_cache[slot].cubin);
        g_ptx_cache[slot].cubin = (uint8_t *)malloc(clen);
        if (g_ptx_cache[slot].cubin) {
            memcpy(g_ptx_cache[slot].cubin, cubin, clen);
            g_ptx_cache[slot].len = clen;
            g_ptx_cache[slot].hash = h;
            g_ptx_cache[slot].sm = sm;
        }
        LeaveCriticalSection(&g_um_cs);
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
            gcl_drv_mod *m = (gcl_drv_mod *)calloc(1, sizeof(*m));
            if (cp && m) {
                memcpy(cp, lpay, lpsz);
                m->comp_buf = cp;
                m->comp_len = lpsz;
                m->comp_sz = lcsz;
                m->uncomp_len = luncomp;
                m->comp_is_zstd = lzstd;
                *module = m;
                return CUDA_SUCCESS;
            }
            if (cp) free(cp);
            if (m) free(m);
        }
    }
    size_t clen = 0; int owned = 0;
    const uint8_t *cubin = extract_cubin_from_fatbin((const uint8_t *)image, &clen, &owned);
    if (cubin && !owned && *(const uint32_t *)cubin == 0x464c457fU) {
        const Elf64_Ehdr *eh = (const Elf64_Ehdr *)cubin;
        size_t esz = (size_t)eh->e_shoff + (size_t)eh->e_shnum * (size_t)eh->e_shentsize;
        if (eh->e_shoff && eh->e_shnum && eh->e_shentsize >= sizeof(Elf64_Shdr) && esz < (256ULL << 20)) {
            const Elf64_Shdr *sh = (const Elf64_Shdr *)(cubin + eh->e_shoff);
            for (uint16_t i = 0; i < eh->e_shnum; i++) {
                if (sh[i].sh_type != 8 /* SHT_NOBITS */) {
                    size_t end = (size_t)sh[i].sh_offset + (size_t)sh[i].sh_size;
                    if (end > esz && end < (256ULL << 20)) esz = end;
                }
            }
            if (eh->e_phoff && eh->e_phnum && eh->e_phentsize >= 56) {
                for (uint16_t i = 0; i < eh->e_phnum; i++) {
                    const uint8_t *ph = cubin + eh->e_phoff + (size_t)i * eh->e_phentsize;
                    uint64_t poff = 0, pfsz = 0;
                    memcpy(&poff, ph + 8, 8);
                    memcpy(&pfsz, ph + 32, 8);
                    size_t end = (size_t)poff + (size_t)pfsz;
                    if (end > esz && end < (256ULL << 20)) esz = end;
                }
            }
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
        if (*(const uint32_t *)raw == 0x466243b1U) raw = *(const uint8_t *const *)(raw + 8);
        if (raw && *(const uint32_t *)raw == 0xba55ed50U) {
            gcl_drv_mod *empty = (gcl_drv_mod *)calloc(1, sizeof(*empty));
            if (!empty) return CUDA_ERROR_OUT_OF_MEMORY;
            *module = empty;
            return CUDA_SUCCESS;
        }
        return CUDA_ERROR_INVALID_IMAGE;
    }
    gcl_drv_mod *m = (gcl_drv_mod *)calloc(1, sizeof(*m));
    if (!m) { if (owned) free((void *)cubin); return CUDA_ERROR_OUT_OF_MEMORY; }
    m->cubin = cubin;
    m->cubin_len = clen;
    m->owns_mem = owned;
    if (g_ndevs > 0 && g_cur_dev >= 0 && g_cur_dev < g_ndevs) {
        mod_prewarm_batch(m, g_cur_dev);
    }
    *module = m;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuModuleLoadDataEx(CUmodule *m, const void *img, unsigned int numOpt, void *opt, void **optVal) {
    (void)numOpt; (void)opt; (void)optVal;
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
        gcl_drv_mod *m = (gcl_drv_mod *)(*module);
        if (m->cubin && !m->owns_mem && m->cubin >= (const uint8_t *)buf && m->cubin < (const uint8_t *)buf + (size_t)sz) {
            size_t cl = m->cubin_len ? m->cubin_len : (size_t)((const uint8_t *)buf + (size_t)sz - m->cubin);
            uint8_t *cp = (uint8_t *)malloc(cl);
            if (cp) { memcpy(cp, m->cubin, cl); m->cubin = cp; m->cubin_len = cl; m->owns_mem = 1; }
        }
    }
    free(buf);
    NLOG("[nvcuda] cuModuleLoad('%s', sz=%ld) -> %d\n", fname, sz, (int)r);
    return r;
}
DLLEXPORT CUresult cuModuleLoadFatBinary(CUmodule *m, const void *fatCubin) { return cuModuleLoadData(m, fatCubin); }
static uint64_t fnv1a64(const char *s) {
    uint64_t h = 14695981039346656037ULL;
    while (*s) { h ^= (uint8_t)*s++; h *= 1099511628211ULL; }
    return h ? h : 1;
}

static void gcl_bloom_add(uint64_t b[2], uint64_t h) {
    b[0] |= (1ULL << (h & 63U)) | (1ULL << ((h >> 6) & 63U));
    b[1] |= (1ULL << ((h >> 12) & 63U)) | (1ULL << ((h >> 18) & 63U));
}

static int gcl_bloom_may_have(const uint64_t b[2], uint64_t h) {
    uint64_t m0 = (1ULL << (h & 63U)) | (1ULL << ((h >> 6) & 63U));
    uint64_t m1 = (1ULL << ((h >> 12) & 63U)) | (1ULL << ((h >> 18) & 63U));
    return ((b[0] & m0) == m0) && ((b[1] & m1) == m1);
}

static void mod_build_sh_ht(gcl_drv_mod *m) {
    if (m->sh_built || !m->cubin) return;
    m->sh_built = 1;
    const uint8_t *b = m->cubin;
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
            gcl_bloom_add(m->text_bloom, fh);
            if (tcnt == 0) single_nm = fnm;
            tcnt++;
        }
    }
    m->text_cnt = tcnt;
    m->single_text_name = (tcnt == 1) ? single_nm : NULL;
    m->sh_ht = ht;
    m->sh_cap = cap;
}

static int mod_find_sh(gcl_drv_mod *m, const Elf64_Shdr *sh, const char *shstr, const char *name) {
    if (!m->sh_built) mod_build_sh_ht(m);
    if (!m->sh_ht || !m->sh_cap) return -1;
    uint64_t h = fnv1a64(name);
    uint32_t mask = m->sh_cap - 1;
    uint32_t slot = (uint32_t)h & mask;
    while (m->sh_ht[slot].idx) {
        if (m->sh_ht[slot].hash == h) {
            int i = (int)m->sh_ht[slot].idx - 1;
            if (strcmp(shstr + sh[i].sh_name, name) == 0) return i;
        }
        slot = (slot + 1) & mask;
    }
    return -1;
}

static gcl_drv_func *mod_fn_ht_get(gcl_drv_mod *m, const char *name, int dev) {
    if (!m->fn_ht || !m->fn_cap) return NULL;
    uint64_t h = fnv1a64(name);
    uint32_t mask = m->fn_cap - 1;
    uint32_t slot = (uint32_t)h & mask;
    while (m->fn_ht[slot].fn) {
        if (m->fn_ht[slot].hash == h) {
            gcl_drv_func *cf = (gcl_drv_func *)m->fn_ht[slot].fn;
            if (cf->dev == dev && strcmp(cf->name, name) == 0) return cf;
        }
        slot = (slot + 1) & mask;
    }
    return NULL;
}

static void mod_fn_ht_put(gcl_drv_mod *m, gcl_drv_func *fn) {
    if (!m->fn_ht || (m->fn_cnt + 1) * 2 >= m->fn_cap) {
        uint32_t ncap = m->fn_cap ? m->fn_cap * 2 : 256;
        gcl_fn_ent *nht = (gcl_fn_ent *)calloc(ncap, sizeof(*nht));
        if (!nht) return;
        uint32_t nmask = ncap - 1;
        for (uint32_t i = 0; i < m->fn_cap; ++i) {
            if (m->fn_ht[i].fn) {
                uint32_t sl = (uint32_t)m->fn_ht[i].hash & nmask;
                while (nht[sl].fn) sl = (sl + 1) & nmask;
                nht[sl] = m->fn_ht[i];
            }
        }
        free(m->fn_ht);
        m->fn_ht = nht;
        m->fn_cap = ncap;
    }
    uint64_t h = fnv1a64(fn->name);
    uint32_t mask = m->fn_cap - 1;
    uint32_t slot = (uint32_t)h & mask;
    while (m->fn_ht[slot].fn) slot = (slot + 1) & mask;
    m->fn_ht[slot].hash = h;
    m->fn_ht[slot].fn = fn;
    m->fn_cnt++;
}

#define GCL_MAX_FN_CACHE 65536
static gcl_drv_func *g_fn_cache[GCL_MAX_FN_CACHE];
static int g_fn_cache_n = 0;

DLLEXPORT CUresult cuModuleUnload(CUmodule hmod) {
    if (!hmod) return CUDA_SUCCESS;
    flush_all_batches();
    gcl_drv_mod *m = (gcl_drv_mod *)hmod;
    if (!m->cubin) {
        if (m->comp_buf) free(m->comp_buf);
        if (m->cb3_va) cuMemFree_v2((CUdeviceptr)m->cb3_va);
        if (m->cb4_va) cuMemFree_v2((CUdeviceptr)m->cb4_va);
        if (m->cb4) free(m->cb4);
        free(m);
        return CUDA_SUCCESS;
    }
    for (int i = 0; i < g_fn_cache_n; ) {
        if (g_fn_cache[i] && g_fn_cache[i]->mod == m) {
            if (g_fn_cache[i]->prog_id) {
                drv_req(g_devs[g_fn_cache[i]->dev].h, GCL6_OP_UNLOAD, g_fn_cache[i]->prog_id, 0, NULL, 0, NULL, NULL);
            }
            free(g_fn_cache[i]);
            g_fn_cache[i] = g_fn_cache[--g_fn_cache_n];
        } else {
            i++;
        }
    }
    if (m->cb3_va) { cuMemFree_v2((CUdeviceptr)m->cb3_va); m->cb3_va = 0ULL; }
    if (m->cb4_va) { cuMemFree_v2((CUdeviceptr)m->cb4_va); m->cb4_va = 0ULL; }
    if (m->cb4) { free(m->cb4); m->cb4 = NULL; }
    if (m->comp_buf) { free(m->comp_buf); m->comp_buf = NULL; }
    if (m->sh_ht) free(m->sh_ht);
    if (m->fn_ht) free(m->fn_ht);
    if (m->owns_mem) free((void *)m->cubin);
    free(m);
    return CUDA_SUCCESS;
}

typedef struct {
    uint32_t st_name; uint8_t st_info, st_other; uint16_t st_shndx;
    uint64_t st_value, st_size;
} gcl_elf64_sym_t;

DLLEXPORT CUresult cuModuleGetFunction(CUfunction *hfunc, CUmodule hmod, const char *name) {
    NLOG("[nvcuda] cuModuleGetFunction(%s)\n", name ? name : "?");
    if (!hfunc || !hmod || !name || !g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_mod *m = (gcl_drv_mod *)hmod;
    if (!m->cubin && m->comp_buf) mod_ensure_cubin(m);
    if (!m->cubin) {
        return CUDA_ERROR_NOT_FOUND;
    }
    if (!m->sh_built) mod_build_sh_ht(m);
    if (!m->text_cnt) {
        if (nlog_enabled()) { fprintf(stderr, "[nvcuda] getFn MISS text_cnt=0 name=%s\n", name); fflush(stderr); }
        return CUDA_ERROR_NOT_FOUND;
    }
    if (m->single_text_name) {
        if (strcmp(m->single_text_name, name) != 0) {
            if (nlog_enabled()) { fprintf(stderr, "[nvcuda] getFn MISS single='%s' != '%s'\n", m->single_text_name, name); fflush(stderr); }
            return CUDA_ERROR_NOT_FOUND;
        }
    } else {
        uint64_t nh = fnv1a64(name);
        if (!gcl_bloom_may_have(m->text_bloom, nh)) {
            if (nlog_enabled()) { fprintf(stderr, "[nvcuda] getFn MISS bloom name=%s (tcnt=%u)\n", name, m->text_cnt); fflush(stderr); }
            return CUDA_ERROR_NOT_FOUND;
        }
    }
    gcl_drv_func *cached = mod_fn_ht_get(m, name, g_cur_dev);
    if (cached) {
        *hfunc = cached;
        return CUDA_SUCCESS;
    }
    const uint8_t *b = m->cubin;
    const Elf64_Ehdr *eh = (const Elf64_Ehdr *)b;
    const Elf64_Shdr *sh = (const Elf64_Shdr *)(b + eh->e_shoff);
    const char *shstr = (const char *)(b + sh[eh->e_shstrndx].sh_offset);
    char tname[1060], sname[1060], lname[1060], iname[1060], c2name[1060];
    snprintf(tname, sizeof(tname), ".text.%s", name);
    int ti = mod_find_sh(m, sh, shstr, tname);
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

    gcl_drv_func *fn = (gcl_drv_func *)calloc(1, sizeof(*fn));
    if (!fn) return CUDA_ERROR_OUT_OF_MEMORY;
    fn->mod = m;
    fn->dev = g_cur_dev;
    fn->smem_carveout = -1;
    fn->barriers = 1U;
    snprintf(fn->name, sizeof(fn->name), "%s", name);

    const uint8_t *text = b + sh[ti].sh_offset;
    size_t text_sz = (size_t)sh[ti].sh_size;
    fn->regs = sh[ti].sh_info >> 24;
    const uint8_t *c2 = NULL;
    size_t c2_sz = 0;
    uint32_t local_sz = 0, frame_sz = 0, stack_sz = 0, max_stack_sz = 0, crs_sz = 0;
    const char *dk_ei = getenv("GCL6_DUMP_KERN");
    int log_ei = (dk_ei && dk_ei[0] && strstr(name, dk_ei)) ? 1 : 0;
    int si = mod_find_sh(m, sh, shstr, sname);
    if (si >= 0) fn->shmem = (uint32_t)sh[si].sh_size;
    int li = mod_find_sh(m, sh, shstr, lname);
    if (li >= 0) local_sz = (uint32_t)sh[li].sh_size;
    int c2i = mod_find_sh(m, sh, shstr, c2name);
    if (c2i >= 0) { c2 = b + sh[c2i].sh_offset; c2_sz = (size_t)sh[c2i].sh_size; }
    int ii = mod_find_sh(m, sh, shstr, iname);
    if (ii >= 0) {
        const uint8_t *d = b + sh[ii].sh_offset;
        size_t p = 0;
        while (p + 4 <= sh[ii].sh_size) {
            uint8_t fmt = d[p], attr = d[p + 1];
            uint16_t asz = *(const uint16_t *)(d + p + 2);
            p += 4;
            if (fmt == 4 && p + asz > sh[ii].sh_size) break;
            if (fmt == 4 && attr == 0x17 && asz == 12 && fn->nparams < 256) {
                uint16_t ord = *(const uint16_t *)(d + p + 4);
                uint16_t off = *(const uint16_t *)(d + p + 6);
                uint32_t flags = *(const uint32_t *)(d + p + 8);
                uint16_t psz = (uint16_t)(flags >> 18);
                fn->kp[fn->nparams++] = (gcl_kparam){ ord, off, psz };
                if (off + psz > fn->param_bytes) fn->param_bytes = off + psz;
            } else if (fmt == 4 && attr == 0x11 && asz >= 8) { /* EIATTR_FRAME_SIZE */
                uint32_t v = *(const uint32_t *)(d + p + 4);
                if (v > frame_sz) frame_sz = v;
            } else if (fmt == 4 && attr == 0x12 && asz >= 8) { /* EIATTR_MIN_STACK_SIZE */
                uint32_t v = *(const uint32_t *)(d + p + 4);
                if (v > stack_sz) stack_sz = v;
            } else if (fmt == 4 && attr == 0x23 && asz >= 8) { /* EIATTR_MAX_STACK_SIZE */
                uint32_t v = *(const uint32_t *)(d + p + 4);
                if (v > max_stack_sz) max_stack_sz = v;
            } else if ((fmt == 4 || fmt == 3) && attr == 0x1E) { /* EIATTR_CRS_STACK_SIZE */
                uint32_t v = (fmt == 4 && asz >= 8) ? *(const uint32_t *)(d + p + 4)
                           : ((fmt == 4 && asz >= 4) ? *(const uint32_t *)(d + p) : (uint32_t)asz);
                if (v > crs_sz) crs_sz = v;
            } else if ((fmt == 2 || fmt == 1) && attr == 0x4C) { /* EIATTR_NUM_BARRIERS */
                uint32_t nb = (fmt == 1) ? (uint32_t)(asz & 0xFFU) : (uint32_t)asz;
                if (nb >= 1U && nb <= 16U) fn->barriers = nb;
            }
            if (log_ei && attr != 0x17) {
                uint32_t ev = (fmt == 4 && asz >= 8) ? *(const uint32_t *)(d + p + 4)
                            : ((fmt == 4 && asz >= 4) ? *(const uint32_t *)(d + p) : (uint32_t)asz);
                fprintf(stderr, "[EI-FN] %s fmt=%u attr=0x%02x asz=%u val=%u\n", name, fmt, attr, asz, ev);
            }
            if (fmt == 4) p += asz;
        }
    }
    /* NVIDIA nvcc stores EIATTR_FRAME_SIZE (0x11) and EIATTR_MIN_STACK_SIZE (0x12)
     * in the module-wide .nv.info section keyed by STT_FUNC symbol index.
     * Note: a single .text.<name> section may have multiple STT_FUNC symbols
     * (weak aliases/helpers before the real STB_GLOBAL entry at sh_info & 0x00FFFFFF),
     * so match every STT_FUNC symbol belonging to section ti. */
    {
        int mi = mod_find_sh(m, sh, shstr, ".nv.info");
        int symi = -1;
        for (int s = 0; s < eh->e_shnum; s++) {
            if (sh[s].sh_type == 2 /* SHT_SYMTAB */) { symi = s; break; }
        }
        if (mi >= 0 && symi >= 0 && sh[symi].sh_entsize >= sizeof(gcl_elf64_sym_t)) {
            const uint8_t *symbase = b + sh[symi].sh_offset;
            size_t esz = (size_t)sh[symi].sh_entsize;
            size_t nsyms = (size_t)(sh[symi].sh_size / esz);
            const uint8_t *d = b + sh[mi].sh_offset;
            size_t p = 0;
            while (p + 4 <= sh[mi].sh_size) {
                uint8_t fmt = d[p], attr = d[p + 1];
                uint16_t asz = *(const uint16_t *)(d + p + 2);
                p += 4;
                if (fmt == 4 && p + asz > sh[mi].sh_size) break;
                if (fmt == 4 && (attr == 0x11 || attr == 0x12 || attr == 0x23 || attr == 0x1E) && asz >= 8) {
                    uint32_t sym_idx = *(const uint32_t *)(d + p);
                    uint32_t v = *(const uint32_t *)(d + p + 4);
                    if (sym_idx < nsyms) {
                        const gcl_elf64_sym_t *sym = (const gcl_elf64_sym_t *)(symbase + (size_t)sym_idx * esz);
                        if (sym->st_shndx == (uint16_t)ti && (sym->st_info & 0x0F) == 2 /* STT_FUNC */) {
                            if (attr == 0x11 && v > frame_sz) frame_sz = v;
                            if (attr == 0x12 && v > stack_sz) stack_sz = v;
                            if (attr == 0x23 && v > max_stack_sz) max_stack_sz = v;
                            if (attr == 0x1E && v > crs_sz) crs_sz = v;
                            if (log_ei) {
                                fprintf(stderr, "[EI-MOD] %s attr=0x%02x val=%u\n", name, attr, v);
                            }
                        }
                    }
                }
                if (fmt == 4) p += asz;
            }
        }
    }
    {
        uint64_t max_lmem = local_sz;
        uint64_t eff_fr = frame_sz;
        if (stack_sz > eff_fr) eff_fr = stack_sz;
        if (max_stack_sz != 0xFFFFFFFFU && max_stack_sz > eff_fr) eff_fr = max_stack_sz;
        uint64_t total_lmem = max_lmem + eff_fr + (uint64_t)crs_sz;
        if (total_lmem > 0x00fffda0ULL) total_lmem = 0x00fffda0ULL;
        fn->lmem = total_lmem ? (((uint32_t)total_lmem + 31U) & ~31U) : 0U;
        if (log_ei) {
            fprintf(stderr, "[EI-SUM] %s loc=%u fr=%u min=%u max=%u crs=%u -> lmem=%u sh=%u c2=%zu regs=%u bar=%u\n",
                    name, local_sz, frame_sz, stack_sz, max_stack_sz, crs_sz, fn->lmem, fn->shmem, c2_sz, fn->regs, fn->barriers);
            fflush(stderr);
        }
    }
    fn->text = text;
    fn->text_sz = text_sz;
    fn->c2 = c2;
    fn->c2_sz = c2_sz;
    fn->prog_id = 0; /* Lazy-loaded into gcl_kmdf.sys on first launch */
    mod_fn_ht_put(m, fn);
    if (g_fn_cache_n < GCL_MAX_FN_CACHE) {
        g_fn_cache[g_fn_cache_n++] = fn;
    }
    *hfunc = fn;
    return CUDA_SUCCESS;
}

static void mod_ensure_cb34(gcl_drv_mod *m, int dev);
static void mod_prewarm_batch(gcl_drv_mod *m, int dev) {
    if (!m || !m->cubin || m->cubin_len > (4U << 20) || dev < 0 || dev >= g_ndevs || getenv("GCL6_NO_PREWARM")) return;
    if (!m->sh_built) mod_build_sh_ht(m);
    /* Only pre-warm compact/medium modules (2..64 kernels, total <= 4 MiB); skip giant cuBLAS fatbins! */
    if (m->text_cnt < 2U || m->text_cnt > 64U) return;
    mod_ensure_cb34(m, dev);
    const uint8_t *b = m->cubin;
    const Elf64_Ehdr *eh = (const Elf64_Ehdr *)b;
    const Elf64_Shdr *sh = (const Elf64_Shdr *)(b + eh->e_shoff);
    const char *shstr = (const char *)(b + sh[eh->e_shstrndx].sh_offset);
    gcl_drv_func *fns[64];
    uint32_t nf = 0U;
    size_t total_payload = 0U;
    int old_dev = g_cur_dev;
    g_cur_dev = dev;
    for (int i = 0; i < eh->e_shnum && nf < 64U; i++) {
        const char *nm = shstr + sh[i].sh_name;
        if (strncmp(nm, ".text.", 6) != 0 || sh[i].sh_size == 0) continue;
        CUfunction hf = NULL;
        if (cuModuleGetFunction(&hf, (CUmodule)m, nm + 6) == CUDA_SUCCESS && hf) {
            gcl_drv_func *fn = (gcl_drv_func *)hf;
            if (!fn->prog_id && fn->text && fn->text_sz > 0 && fn->text_sz <= 4194304U && fn->c2_sz <= 65536U) {
                fns[nf++] = fn;
                total_payload += fn->text_sz + fn->c2_sz;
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
        items[k].text_len = (uint32_t)fns[k]->text_sz;
        memcpy(blob + off, fns[k]->text, fns[k]->text_sz);
        off += (uint32_t)fns[k]->text_sz;
        if (fns[k]->c2 && fns[k]->c2_sz > 0) {
            items[k].c2_off = off;
            items[k].c2_len = (uint32_t)fns[k]->c2_sz;
            memcpy(blob + off, fns[k]->c2, fns[k]->c2_sz);
            off += (uint32_t)fns[k]->c2_sz;
        }
    }
    uint64_t lbhdr[8] = {
        GCL6_MAGIC, GCL6_OP_LOAD_BATCH, (uint64_t)nf, 0ULL,
        m->cb3_va, (uint64_t)m->cb3_sz, m->cb4_va, (uint64_t)m->cb4_sz
    };
    uint64_t lbrep[8] = { 0 };
    if (drv_req_hdr(g_devs[dev].h, lbhdr, blob, total_bytes, lbrep) == 0 && lbrep[2] == nf) {
        for (uint32_t k = 0; k < nf; k++) {
            fns[k]->prog_id = items[k].prog_id;
            fns[k]->code_va = items[k].code_va;
            fns[k]->cb2_va = items[k].cb2_va;
        }
        NLOG("[nvcuda] mod_prewarm_batch: loaded %u kernels (%u KiB) in 1 IOCTL\n", nf, total_bytes >> 10);
    }
    free(blob);
}

DLLEXPORT CUresult cuModuleGetGlobal_v2(CUdeviceptr *dptr, size_t *bytes, CUmodule hmod, const char *name);
static void mod_ensure_cb34(gcl_drv_mod *m, int dev) {
    if (!m || !m->cubin || dev < 0 || dev >= g_ndevs) return;
    if (!m->cb3_checked) {
        m->cb3_checked = 1;
        const uint8_t *b = m->cubin;
        const Elf64_Ehdr *eh = (const Elf64_Ehdr *)b;
        const Elf64_Shdr *sh = (const Elf64_Shdr *)(b + eh->e_shoff);
        const char *shstr = (const char *)(b + sh[eh->e_shstrndx].sh_offset);
        int c3i = mod_find_sh(m, sh, shstr, ".nv.constant3");
        if (c3i >= 0 && sh[c3i].sh_size > 0 && sh[c3i].sh_size <= 65536) {
            m->cb3 = b + sh[c3i].sh_offset;
            m->cb3_sz = (size_t)sh[c3i].sh_size;
            int old_dev = g_cur_dev;
            g_cur_dev = dev;
            CUdeviceptr dcb = 0;
            size_t alloc_sz = (m->cb3_sz + 255U) & ~(size_t)255U;
            if (cuMemAlloc_v2(&dcb, alloc_sz) == CUDA_SUCCESS && dcb) {
                if (cuMemcpyHtoD_v2(dcb, m->cb3, m->cb3_sz) == CUDA_SUCCESS) {
                    m->cb3_va = (uint64_t)dcb;
                    m->cb3_dev = dev;
                } else {
                    cuMemFree_v2(dcb);
                }
            }
            g_cur_dev = old_dev;
        }
    }
    if (!m->cb4_checked) {
        m->cb4_checked = 1;
        const uint8_t *b = m->cubin;
        const Elf64_Ehdr *eh = (const Elf64_Ehdr *)b;
        const Elf64_Shdr *sh = (const Elf64_Shdr *)(b + eh->e_shoff);
        const char *shstr = (const char *)(b + sh[eh->e_shstrndx].sh_offset);
        int c4i = mod_find_sh(m, sh, shstr, ".nv.constant4");
        if (c4i >= 0 && sh[c4i].sh_size > 0 && sh[c4i].sh_size <= 65536) {
            uint8_t *buf = (uint8_t *)malloc((size_t)sh[c4i].sh_size);
            if (buf) {
                memcpy(buf, b + sh[c4i].sh_offset, (size_t)sh[c4i].sh_size);
                typedef struct { uint64_t r_offset; uint64_t r_info; } Elf64_Rel_t;
                typedef struct { uint64_t r_offset; uint64_t r_info; int64_t r_addend; } Elf64_Rela_t;
                int rli = mod_find_sh(m, sh, shstr, ".rel.nv.constant4");
                int rai = mod_find_sh(m, sh, shstr, ".rela.nv.constant4");
                int ri = (rli >= 0) ? rli : rai;
                int is_rela = (rli < 0 && rai >= 0);
                int nrel_ok = 0;
                int old_dev = g_cur_dev;
                g_cur_dev = dev;
                if (ri >= 0 && sh[ri].sh_link < eh->e_shnum) {
                    const Elf64_Shdr *symsh = &sh[sh[ri].sh_link];
                    if (symsh->sh_link < eh->e_shnum && symsh->sh_entsize >= sizeof(gcl_elf64_sym_t)) {
                        const char *strtab = (const char *)(b + sh[symsh->sh_link].sh_offset);
                        const uint8_t *symbase = b + symsh->sh_offset;
                        size_t nsyms = (size_t)(symsh->sh_size / symsh->sh_entsize);
                        size_t esz = sh[ri].sh_entsize ? (size_t)sh[ri].sh_entsize
                                   : (is_rela ? sizeof(Elf64_Rela_t) : sizeof(Elf64_Rel_t));
                        size_t nrel = (size_t)(sh[ri].sh_size / esz);
                        const uint8_t *rbase = b + sh[ri].sh_offset;
                        for (size_t k = 0; k < nrel; k++) {
                            uint64_t roff = 0, rinfo = 0;
                            int64_t radd = 0;
                            if (is_rela) {
                                const Elf64_Rela_t *re = (const Elf64_Rela_t *)(rbase + k * esz);
                                roff = re->r_offset; rinfo = re->r_info; radd = re->r_addend;
                            } else {
                                const Elf64_Rel_t *re = (const Elf64_Rel_t *)(rbase + k * esz);
                                roff = re->r_offset; rinfo = re->r_info;
                            }
                            uint32_t symi = (uint32_t)(rinfo >> 32);
                            uint32_t rtype = (uint32_t)(rinfo & 0xffffffffU);
                            if (rtype == 2 /* R_CUDA_64 */ && symi < nsyms && roff + 8 <= sh[c4i].sh_size) {
                                const gcl_elf64_sym_t *sym = (const gcl_elf64_sym_t *)(symbase + (size_t)symi * symsh->sh_entsize);
                                const char *sname = strtab + sym->st_name;
                                CUdeviceptr gva = 0;
                                if (cuModuleGetGlobal_v2(&gva, NULL, (CUmodule)m, sname) == CUDA_SUCCESS && gva) {
                                    uint64_t orig = 0;
                                    memcpy(&orig, buf + roff, 8);
                                    uint64_t patched = gva + (uint64_t)(is_rela ? radd : (int64_t)orig);
                                    memcpy(buf + roff, &patched, 8);
                                    nrel_ok++;
                                }
                            }
                        }
                    }
                }
                m->cb4 = buf;
                m->cb4_sz = (size_t)sh[c4i].sh_size;
                {
                    CUdeviceptr dcb = 0;
                    size_t alloc_sz = (m->cb4_sz + 255U) & ~(size_t)255U;
                    if (cuMemAlloc_v2(&dcb, alloc_sz) == CUDA_SUCCESS && dcb) {
                        if (cuMemcpyHtoD_v2(dcb, m->cb4, m->cb4_sz) == CUDA_SUCCESS) {
                            m->cb4_va = (uint64_t)dcb;
                            m->cb4_dev = dev;
                        } else {
                            cuMemFree_v2(dcb);
                        }
                    }
                }
                g_cur_dev = old_dev;
                NLOG("[nvcuda] CB4 per-mod VRAM va=0x%llx sz=%zu relocs=%d\n", (unsigned long long)m->cb4_va, m->cb4_sz, nrel_ok);
            }
        }
    }
}

static CUresult ensure_prog_loaded_dev(gcl_drv_func *fn, int dev) {
    if (dev < 0 || dev >= g_ndevs) dev = (fn->dev >= 0 && fn->dev < g_ndevs) ? fn->dev : 0;
    gcl_drv_mod *m = fn->mod;
    if (m && m->cubin && g_ndevs > 0) {
        mod_ensure_cb34(m, dev);
        if (m->cb3 && (!m->cb3_va || m->cb3_dev != dev)) {
            static gcl_drv_mod *g_last_cb3_mod[GCL_MAX_DEVS] = { 0 };
            if (g_last_cb3_mod[dev] != m) {
                if (g_devs[dev].nbatch) flush_dev_batch(dev);
                drv_req(g_devs[dev].h, GCL6_OP_SET_CB3, 0, 0, m->cb3, (uint32_t)m->cb3_sz, NULL, NULL);
                g_last_cb3_mod[dev] = m;
                g_devs[dev].um_dirty = 1;
            }
        }
        if (m->cb4 && (!m->cb4_va || m->cb4_dev != dev)) {
            static gcl_drv_mod *g_last_cb4_mod[GCL_MAX_DEVS] = { 0 };
            if (g_last_cb4_mod[dev] != m) {
                if (g_devs[dev].nbatch) flush_dev_batch(dev);
                drv_req(g_devs[dev].h, GCL6_OP_SET_CB4, 0, 0, m->cb4, (uint32_t)m->cb4_sz, NULL, NULL);
                g_last_cb4_mod[dev] = m;
                g_devs[dev].um_dirty = 1;
            }
        }
    }
    if (fn->prog_id_dev[dev]) return CUDA_SUCCESS;
    if (dev == fn->dev && fn->prog_id) {
        fn->prog_id_dev[dev] = fn->prog_id;
        fn->code_va_dev[dev] = fn->code_va;
        fn->cb2_va_dev[dev] = fn->cb2_va;
        return CUDA_SUCCESS;
    }
    uint64_t load_rep[8] = { 0 };
    uint64_t c3va = (m && m->cb3_va && m->cb3_dev == dev) ? m->cb3_va : 0ULL, c3sz = c3va ? (uint64_t)m->cb3_sz : 0ULL;
    uint64_t c4va = (m && m->cb4_va && m->cb4_dev == dev) ? m->cb4_va : 0ULL, c4sz = c4va ? (uint64_t)m->cb4_sz : 0ULL;
    int rc;
    if (fn->c2 && fn->c2_sz > 0 && fn->c2_sz <= 65536 && fn->text_sz <= 4194304) {
        uint8_t *tmp = (uint8_t *)malloc(fn->text_sz + fn->c2_sz);
        if (!tmp) return CUDA_ERROR_OUT_OF_MEMORY;
        memcpy(tmp, fn->text, fn->text_sz);
        memcpy(tmp + fn->text_sz, fn->c2, fn->c2_sz);
        uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_LOAD, 1ULL, fn->c2_sz, c3va, c3sz, c4va, c4sz };
        rc = drv_req_hdr(g_devs[dev].h, hdr, tmp, (uint32_t)(fn->text_sz + fn->c2_sz), load_rep);
        free(tmp);
    } else {
        uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_LOAD, 1ULL, 0ULL, c3va, c3sz, c4va, c4sz };
        rc = drv_req_hdr(g_devs[dev].h, hdr, fn->text, (uint32_t)fn->text_sz, load_rep);
    }
    if (rc != 0 || !load_rep[2]) {
        fprintf(stderr, "[nvcuda] OP_LOAD fail dev=%d fn=%s text=%zu c2=%zu rc=%d\n",
                dev, fn->name, fn->text_sz, fn->c2_sz, rc);
        fflush(stderr);
        return CUDA_ERROR_UNKNOWN;
    }
    fn->prog_id_dev[dev] = (uint32_t)load_rep[2];
    fn->code_va_dev[dev] = load_rep[3];
    fn->cb2_va_dev[dev] = load_rep[4];
    if (dev == fn->dev) {
        fn->prog_id = (uint32_t)load_rep[2];
        fn->code_va = load_rep[3];
        fn->cb2_va = load_rep[4];
    }
    return CUDA_SUCCESS;
}
static CUresult ensure_prog_loaded(gcl_drv_func *fn) {
    return ensure_prog_loaded_dev(fn, (g_cur_dev >= 0 && g_cur_dev < g_ndevs) ? g_cur_dev : fn->dev);
}

/* static int g_capturing defined earlier */
static __declspec(thread) uint32_t g_cap_ev_rec = 0, g_cap_ev_wait = 0;
static __declspec(thread) uintptr_t g_cap_streams[32];
static __declspec(thread) int32_t g_cap_stream_last[32];
static __declspec(thread) int32_t g_cap_stream_xdep[32];
static __declspec(thread) uint32_t g_cap_nstreams = 0;
static __declspec(thread) uint8_t g_cap_node_sidx[4096];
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
static void gcl_capture_push(const GCL6_LAUNCH_EX *ex, gcl_drv_func *fn, unsigned int dyn_shmem, int dev, CUstream hStream);

DLLEXPORT CUresult cuLaunchKernel(
    CUfunction f, unsigned int gx, unsigned int gy, unsigned int gz,
    unsigned int bx, unsigned int by, unsigned int bz,
    unsigned int sharedMemBytes, CUstream hStream, void **kernelParams, void **extra) {
    (void)hStream;
    if (!f) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_func *fn = (gcl_drv_func *)f;
    { static int g_lc = 0; if (g_lc < 15) { g_lc++; MLOG("[ms] launch#%d %s g=%u,%u,%u b=%u,%u,%u sh=%u\n", g_lc, fn->name, gx, gy, gz, bx, by, bz, sharedMemBytes ? sharedMemBytes : fn->shmem); } }
    ALOG("[after] cuLaunchKernel(%s, %u,%u,%u, %u,%u,%u)\n", fn->name, gx, gy, gz, bx, by, bz);
    int ldev = (g_cur_dev >= 0 && g_cur_dev < g_ndevs) ? g_cur_dev : fn->dev;
    if (ldev < 0 || ldev >= g_ndevs) ldev = 0;
    CUresult lrc = ensure_prog_loaded_dev(fn, ldev);
    if (lrc != CUDA_SUCCESS) return lrc;
    gcl_drv_dev *dc = &g_devs[ldev];
    if (dc->d2d_q_cnt) { CUresult dr = flush_dev_d2d_q(ldev); if (dr != CUDA_SUCCESS) return dr; }
    if (dc->w32_cnt) { CUresult wr = flush_dev_w32_why(ldev, 6); if (wr != CUDA_SUCCESS) return wr; }
    if (dc->nbatch >= (GCL_MAX_BATCH / 2U)) {
        CUresult r = flush_dev_batch(ldev);
        if (r != CUDA_SUCCESS) return r;
    }
    GCL6_LAUNCH_EX *ex = &dc->batch[dc->nbatch];
    ex->magic = GCL6_MAGIC;
    ex->grid[0] = gx; ex->grid[1] = gy; ex->grid[2] = gz;
    ex->block[0] = bx; ex->block[1] = by; ex->block[2] = bz;
    ex->shared_bytes = fn->shmem + sharedMemBytes;
    ex->regs = gcl_pack_launch_regs(fn, ex->shared_bytes);
    ex->lmem_bytes = fn->lmem;
    ex->prog_id = fn->prog_id_dev[ldev];
    ex->buf_count = 0;
    ex->param_bytes = fn->param_bytes;
    if (kernelParams) {
        for (int i = 0; i < fn->nparams; ++i) {
            if (fn->kp[i].off + fn->kp[i].sz <= 4096 && kernelParams[fn->kp[i].ord]) {
                memcpy(ex->params + fn->kp[i].off, kernelParams[fn->kp[i].ord], fn->kp[i].sz);
            }
        }
    } else if (extra) {
        void *buf = NULL;
        size_t sz = 0;
        for (int i = 0; extra[i] != NULL; ++i) {
            uintptr_t tag = (uintptr_t)extra[i];
            if (tag == 1) { buf = extra[++i]; }
            else if (tag == 2) { sz = *(size_t *)extra[++i]; }
        }
        if (buf && sz > 0) {
            if (sz > 4096) sz = 4096;
            memcpy(ex->params, buf, sz);
            ex->param_bytes = (uint32_t)sz;
        }
    }
    if (g_capturing) {
        ex->rep[0] = 0ULL;
        ex->rep[1] = 0ULL;
        ex->rep[2] = 0ULL;
        ex->rep[3] = 0ULL;
        if (ex->param_bytes < 4096U) memset(ex->params + ex->param_bytes, 0, 4096U - ex->param_bytes);
        gcl_capture_push(ex, fn, sharedMemBytes, ldev, hStream);
        return CUDA_SUCCESS;
    }
    if (getenv("GCL6_INK_WATCH") && strstr(fn->name, "k_get_rows_float")) {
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
    dc->batch_code_va[dc->nbatch] = fn->code_va_dev[ldev];
    dc->batch_cb2_va[dc->nbatch] = fn->cb2_va_dev[ldev];
    dc->batch_cb2_sz[dc->nbatch] = (uint32_t)fn->c2_sz;
    dc->batch_cb3_va[dc->nbatch] = (fn->mod && fn->mod->cb3_va && fn->mod->cb3_dev == ldev) ? fn->mod->cb3_va : 0ULL;
    dc->batch_cb3_sz[dc->nbatch] = dc->batch_cb3_va[dc->nbatch] ? (uint32_t)fn->mod->cb3_sz : 0U;
    dc->batch_cb4_va[dc->nbatch] = (fn->mod && fn->mod->cb4_va && fn->mod->cb4_dev == ldev) ? fn->mod->cb4_va : 0ULL;
    dc->batch_cb4_sz[dc->nbatch] = dc->batch_cb4_va[dc->nbatch] ? (uint32_t)fn->mod->cb4_sz : 0U;
    {
        uint64_t cur_st = (uint64_t)(uintptr_t)hStream;
        int cur_nb = gcl_stream_is_nb_raw(hStream);
        if (!dc->hw_pending && dc->nbatch == 0U) dc->gr_all_nonblocking = cur_nb;
        else dc->gr_all_nonblocking = (dc->gr_all_nonblocking && cur_nb);
        if (dc->last_gr_stream != 0ULL && cur_st != dc->last_gr_stream) dc->gr_multi_stream = 1;
        dc->last_gr_stream = cur_st;
    }
    snprintf(dc->last_kern, sizeof(dc->last_kern), "%s", fn->name);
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
                    fn->name, ldev, gx, gy, gz, bx, by, bz, ex->shared_bytes, ex->lmem_bytes, ex->param_bytes, ex->regs);
            fflush(stderr);
        }
        if (g_dump_kern && g_dump_kern[0] && strstr(fn->name, g_dump_kern)) {
            fprintf(stderr, "[KDUMP] %s pb=%u lmem=%u sh=%u g=(%u,%u,%u) b=(%u,%u,%u) regs=0x%x\n",
                    fn->name, ex->param_bytes, ex->lmem_bytes, ex->shared_bytes, gx, gy, gz, bx, by, bz, ex->regs);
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
    NLOG("[nvcuda] cuLaunchKernel(%s, dev=%d, %u,%u,%u, %u,%u,%u) queued=%u\n",
         fn->name, ldev, gx, gy, gz, bx, by, bz, dc->nbatch);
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
                        ms, (int)kr, fn->name, gx, gy, gz, bx, by, bz, fn->shmem, sharedMemBytes, fn->regs, fn->lmem, fn->barriers);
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

/* ===== Streams / Events / Peer / Errors ===== */
#define GCL_STREAM_MAGIC 0x5354524DU
typedef struct {
    uint32_t magic;
    uint32_t flags;
    int priority;
    int dev;
    unsigned long long id;
} gcl_drv_stream;
static volatile LONG64 g_next_stream_id = 100;
static int gcl_is_stream(CUstream h) {
    return ((uintptr_t)h > 4096U) && (((const gcl_drv_stream *)h)->magic == GCL_STREAM_MAGIC);
}
DLLEXPORT CUresult cuStreamCreateWithPriority(CUstream *phStream, unsigned int flags, int priority);
DLLEXPORT CUresult cuStreamCreate(CUstream *phStream, unsigned int Flags) {
    return cuStreamCreateWithPriority(phStream, Flags, 0);
}
DLLEXPORT CUresult cuStreamDestroy_v2(CUstream hStream) {
    if (gcl_is_stream(hStream)) {
        gcl_drv_stream *s = (gcl_drv_stream *)hStream;
        s->magic = 0U;
        free(s);
    }
    return CUDA_SUCCESS;
}
static volatile LONG64 g_gp_last_end = 0;
static volatile LONG64 g_gp_qcalls = 0;
static volatile LONG64 g_gp_sync_ms = 0;
static volatile LONG64 g_gp_h2d_calls = 0;
static volatile LONG64 g_gp_d2h_calls = 0;
static CUresult gcl_query_hw_pending(int dev) {
    if (dev < 0 || dev >= g_ndevs) return CUDA_SUCCESS;
    gcl_drv_dev *dc = &g_devs[dev];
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
            return CUDA_SUCCESS;
        }
        return CUDA_ERROR_NOT_READY;
    }
    uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_HW_STATUS, 0, 0, 0, 0, 0, 0 }, rep[8] = { 0 };
    GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
    DWORD r2 = 0;
    if (gcl_ioctl(dc->h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &r2, NULL)) {
        if (rep[2] & 2ULL) return CUDA_ERROR_NOT_READY;
    }
    dc->hw_pending = 0;
    dc->pending_tag = 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamSynchronize(CUstream hStream) {
    int dev = (gcl_is_stream(hStream) && ((const gcl_drv_stream *)hStream)->dev >= 0 && ((const gcl_drv_stream *)hStream)->dev < g_ndevs)
        ? ((const gcl_drv_stream *)hStream)->dev
        : ((g_cur_dev >= 0 && g_cur_dev < g_ndevs) ? g_cur_dev : 0);
    if (dev < g_ndevs) {
        if (g_devs[dev].d2d_q_cnt) { CUresult r = flush_dev_d2d_q(dev); if (r != CUDA_SUCCESS) return r; }
        if (g_devs[dev].w32_cnt) { CUresult r = flush_dev_w32_why(dev, 1); if (r != CUDA_SUCCESS) return r; }
        if (g_devs[dev].nbatch) { CUresult r = flush_dev_batch(dev); if (r != CUDA_SUCCESS) return r; }
        if (g_devs[dev].hw_pending) {
            ULONGLONG t0 = GetTickCount64();
            int rc = (int)sync_dev_hw(dev);
            InterlockedAdd64(&g_gp_sync_ms, (LONG64)(GetTickCount64() - t0));
            return rc ? CUDA_ERROR_UNKNOWN : CUDA_SUCCESS;
        }
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamQuery(CUstream hStream) {
    (void)hStream;
    CUresult r = flush_queued_batches_only();
    if (r != CUDA_SUCCESS) return r;
    return gcl_query_hw_pending(g_cur_dev);
}
DLLEXPORT CUresult cuEventCreate(CUevent *phEvent, unsigned int Flags) {
    if (!phEvent) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_event *ev = (gcl_drv_event *)calloc(1, sizeof(gcl_drv_event));
    if (!ev) return CUDA_ERROR_OUT_OF_MEMORY;
    ev->flags = Flags;
    ev->dev = g_cur_dev;
    *phEvent = ev;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuEventDestroy_v2(CUevent hEvent) { if (hEvent) { gcl_drv_event *ev = (gcl_drv_event *)hEvent; if (ev->ipc_ev) CloseHandle(ev->ipc_ev); free(ev); } return CUDA_SUCCESS; }
DLLEXPORT CUresult cuEventRecord(CUevent hEvent, CUstream hStream) {
    if (!hEvent) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_event *ev = (gcl_drv_event *)hEvent;
    if (g_capturing) {
        uint8_t si = gcl_cap_track_stream(hStream);
        int32_t last = g_cap_stream_last[si];
        if (g_cap_stream_xdep[si] > last) last = g_cap_stream_xdep[si];
        ev->cap_node_plus1 = (last >= 0) ? (last + 1) : 0;
        g_cap_ev_rec++;
        return CUDA_SUCCESS;
    }
    (void)hStream;
    ev->dev = g_cur_dev;
    ev->stream = (uint64_t)(uintptr_t)hStream;
    flush_queued_batches_only();
    if (!(ev->flags & 0x2U)) {
        if (g_ndevs > 0 && g_devs[ev->dev].hw_pending) sync_dev_hw(ev->dev);
        QueryPerformanceCounter(&ev->ts);
        ev->ts_pending = 0;
    }
    if (ev->ipc_ev) SetEvent(ev->ipc_ev);
    ev->recorded = 1;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuEventSynchronize(CUevent hEvent) {
    (void)hEvent;
    CUresult r = flush_all_batches();
    if (r != CUDA_SUCCESS) return r;
    if (g_ndevs > 0 && g_devs[g_cur_dev].hw_pending) sync_dev_hw(g_cur_dev);
    if (hEvent && ((gcl_drv_event *)hEvent)->ipc_ev) { WaitForSingleObject(((gcl_drv_event *)hEvent)->ipc_ev, 5000); }
    if (hEvent && ((gcl_drv_event *)hEvent)->ts_pending) {
        QueryPerformanceCounter(&((gcl_drv_event *)hEvent)->ts);
        ((gcl_drv_event *)hEvent)->ts_pending = 0;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuEventQuery(CUevent hEvent) {
    (void)hEvent;
    CUresult r = flush_queued_batches_only();
    if (r != CUDA_SUCCESS) return r;
    return gcl_query_hw_pending(g_cur_dev);
}
DLLEXPORT CUresult cuEventElapsedTime(float *pMilliseconds, CUevent hStart, CUevent hEnd) {
    if (!pMilliseconds || !hStart || !hEnd) return CUDA_ERROR_INVALID_VALUE;
    if (!g_qpc_freq.QuadPart) QueryPerformanceFrequency(&g_qpc_freq);
    if (((gcl_drv_event *)hEnd)->ts_pending) {
        if (g_ndevs > 0 && g_devs[g_cur_dev].hw_pending) sync_dev_hw(g_cur_dev);
        QueryPerformanceCounter(&((gcl_drv_event *)hEnd)->ts);
        ((gcl_drv_event *)hEnd)->ts_pending = 0;
    }
    *pMilliseconds = (float)((double)(((gcl_drv_event *)hEnd)->ts.QuadPart - ((gcl_drv_event *)hStart)->ts.QuadPart) * 1000.0 / (double)g_qpc_freq.QuadPart);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceCanAccessPeer(int *canAccessPeer, CUdevice dev, CUdevice peerDev) {
    if (!canAccessPeer || dev < 0 || dev >= g_ndevs || peerDev < 0 || peerDev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    *canAccessPeer = (dev != peerDev) ? 1 : 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxEnablePeerAccess(CUcontext peerCtx, unsigned int Flags) {
    (void)Flags;
    int pdev = ctx_to_dev(peerCtx);
    int cdev = g_cur_dev;
    if (cdev < 0 || cdev >= g_ndevs || pdev < 0 || pdev >= g_ndevs) return CUDA_ERROR_INVALID_DEVICE;
    if (cdev == pdev) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_dev *sd = &g_devs[cdev];
    sd->peer_enabled_mask |= (1ULL << (unsigned)pdev);
    if (!getenv("GCL6_NO_PEER_BAR1") && !sd->peer_bar1_va[pdev] &&
        g_devs[pdev].bar1_pa != 0ULL && g_devs[pdev].bar1_len >= (16ULL << 20)) {
        uint64_t map_len = g_devs[pdev].bar1_len;
        if (g_devs[pdev].vram_bytes && map_len > g_devs[pdev].vram_bytes) map_len = g_devs[pdev].vram_bytes;
        uint64_t pva = 0ULL, pbid = 0ULL;
        if (drv_req(sd->h, GCL6_OP_MAP_PEER_BAR1, g_devs[pdev].bar1_pa, map_len, NULL, 0, &pva, &pbid) == 0 && pva) {
            sd->peer_bar1_va[pdev] = pva;
            sd->peer_bar1_bid[pdev] = (uint32_t)pbid;
        }
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxDisablePeerAccess(CUcontext peerCtx) { (void)peerCtx; return CUDA_SUCCESS; }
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
    (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported,
    (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported,
    (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported,
    (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported,
    (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported,
    (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported,
    (const void *)et_2131_unsupported, (const void *)et_2131_unsupported, (const void *)et_2131_unsupported
};

DLLEXPORT CUresult cuGetExportTable(const void **ppExportTable, const void *pExportTableId) {
    static const uint8_t uuid_d408[16] = {
        0xd4,0x08,0x20,0x55,0xbd,0xe6,0x70,0x4b,0x8d,0x34,0xba,0x12,0x3c,0x66,0xe1,0xf2
    };
    static const uint8_t uuid_6bd5[16] = {
        0x6b,0xd5,0xfb,0x6c,0x5b,0xf4,0xe7,0x4a,0x89,0x87,0xd9,0x39,0x12,0xfd,0x9d,0xf9
    };
    static const uint8_t uuid_a094[16] = {
        0xa0,0x94,0x79,0x8c,0x2e,0x74,0x2e,0x74,0x93,0xf2,0x08,0x00,0x20,0x0c,0x0a,0x66
    };
    static const uint8_t uuid_c693[16] = {
        0xc6,0x93,0x33,0x6e,0x11,0x21,0xdf,0x11,0xa8,0xc3,0x68,0xf3,0x55,0xd8,0x95,0x93
    };
    static const uint8_t uuid_dd9e[16] = {
        0xdd,0x9e,0x98,0xa4,0xf4,0x10,0x48,0x44,0x99,0xb0,0xe2,0xae,0xb7,0xb4,0x32,0xb5
    };
    static const uint8_t uuid_42d8[16] = {
        0x42,0xd8,0x5a,0x81,0x23,0xf6,0xcb,0x47,0x82,0x98,0xf6,0xe7,0x8a,0x3a,0xec,0xdc
    };
    static const uint8_t uuid_2131[16] = {
        0x21,0x31,0x8c,0x60,0x97,0x14,0x32,0x48,0x8c,0xa6,0x41,0xff,0x73,0x24,0xc8,0xf2
    };
    if (pExportTableId && nlog_enabled()) {
        const uint8_t *u = (const uint8_t *)pExportTableId;
        fprintf(stderr, "[nvcuda] cuGetExportTable uuid=%02x%02x%02x%02x-%02x%02x-%02x%02x-%02x%02x-%02x%02x%02x%02x%02x%02x\n",
                u[0],u[1],u[2],u[3],u[4],u[5],u[6],u[7],u[8],u[9],u[10],u[11],u[12],u[13],u[14],u[15]);
        fflush(stderr);
    }
    if (ppExportTable && pExportTableId) {
        if (memcmp(pExportTableId, uuid_d408, 16) == 0)
            *ppExportTable = g_et_d408;
        else if (memcmp(pExportTableId, uuid_6bd5, 16) == 0)
            *ppExportTable = g_et_6bd5;
        else if (memcmp(pExportTableId, uuid_a094, 16) == 0)
            *ppExportTable = g_et_a094;
        else if (memcmp(pExportTableId, uuid_c693, 16) == 0)
            *ppExportTable = g_et_c693;
        else if (memcmp(pExportTableId, uuid_dd9e, 16) == 0)
            *ppExportTable = g_et_dd9e;
        else if (memcmp(pExportTableId, uuid_42d8, 16) == 0)
            *ppExportTable = g_et_42d8;
        else if (memcmp(pExportTableId, uuid_2131, 16) == 0)
            *ppExportTable = g_et_2131;
        else
            *ppExportTable = g_et_misc;
        return CUDA_SUCCESS;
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
    if (mode) *mode = 2; /* CU_MODULE_LAZY_LOADING */
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuCtxGetFlags(unsigned int *flags) { if (flags) *flags = 0; return CUDA_SUCCESS; }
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
    if (least) *least = 0;
    if (greatest) *greatest = 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetLuid(char *luid, unsigned int *nodeMask, CUdevice dev) {
    if (!luid || !nodeMask || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    memset(luid, 0, 8);
    luid[0] = (char)(dev + 1);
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
    if (src == dst) { *value = 0; return CUDA_SUCCESS; }
    int rebar = (g_devs[dst].vram_bytes > 0 && g_devs[dst].bar1_len >= g_devs[dst].vram_bytes);
    switch (attrib) {
        case 1: /* PERFORMANCE_RANK (lower is better; 0=direct BAR1/NVLink, 1=staged host) */
            *value = rebar ? 0 : 1;
            break;
        case 2: /* ACCESS_SUPPORTED */
            *value = 1;
            break;
        case 3: /* NATIVE_ATOMIC_SUPPORTED */
            *value = rebar ? 1 : 0;
            break;
        default:
            *value = 0;
            break;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemHostAlloc(void **pp, size_t bytesize, unsigned int flags) {
    CUresult r = cuMemAllocHost_v2(pp, bytesize);
    if (r == CUDA_SUCCESS && (flags & 0x02U /* CU_MEMHOSTALLOC_DEVICEMAP */) && pp && *pp && bytesize) {
        CUresult pr = cuMemHostRegister_v2(*pp, bytesize, flags);
        if (pr != CUDA_SUCCESS) {
            cuMemFreeHost(*pp);
            *pp = NULL;
            return pr;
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
} gcl_uva_pin;
#define GCL_MAX_UVA_PINS 1024
static gcl_uva_pin g_uva[GCL_MAX_UVA_PINS];

static uint64_t find_uva_va(const void *p, size_t len, int dev) {
    if (!p || !len) return 0;
    uintptr_t u = (uintptr_t)p;
    for (int i = 0; i < GCL_MAX_UVA_PINS; i++) {
        if (g_uva[i].used && g_uva[i].dev == dev) {
            uintptr_t b = (uintptr_t)g_uva[i].host;
            if (u >= b && u + len <= b + g_uva[i].len && u + len >= u) {
                return (uint64_t)(g_uva[i].gpu_va + (u - b));
            }
        }
    }
    return 0;
}

static void *find_uva_host_ptr(CUdeviceptr gpu_va) {
    for (int i = 0; i < GCL_MAX_UVA_PINS; i++) {
        if (g_uva[i].used && gpu_va >= g_uva[i].gpu_va && gpu_va < g_uva[i].gpu_va + g_uva[i].len) {
            return (void *)((uint8_t *)g_uva[i].host + (gpu_va - g_uva[i].gpu_va));
        }
    }
    for (int i = 0; i < GCL_MAX_UVA_PINS; i++) {
        uintptr_t b = (uintptr_t)g_uva[i].host;
        if (g_uva[i].used && gpu_va >= (CUdeviceptr)b && gpu_va < (CUdeviceptr)(b + g_uva[i].len)) {
            return (void *)(uintptr_t)gpu_va;
        }
    }
    return NULL;
}

/* ===== CUDA Virtual Memory Management (VMM) API (universal 2 MiB granularity) ===== */
#define GCL_VMM_GRAN (2ULL * 1024ULL * 1024ULL)
#define GCL_MAX_VMM_PHYS 4096
#define GCL_MAX_VMM_MAPS 8192

typedef struct {
    int used;
    int dev;
    int refcount;
    uint64_t drv_handle;
    uint64_t phys_pa;
    size_t size;
    uint32_t alloc_type;
    uint32_t handle_types;
} gcl_vmm_phys;

typedef struct {
    int used;
    int dev;
    int phys_slot;
    uint64_t va;
    size_t size;
    size_t phys_off;
    unsigned int access_flags;
    uint64_t rw_mask;
    uint64_t ro_mask;
} gcl_vmm_map;

static gcl_vmm_phys g_vmm_phys[GCL_MAX_VMM_PHYS];
static gcl_vmm_map  g_vmm_maps[GCL_MAX_VMM_MAPS];

DLLEXPORT CUresult cuMemGetAllocationGranularity(size_t *granularity, const void *prop, int option) {
    (void)prop; (void)option;
    if (!granularity) return CUDA_ERROR_INVALID_VALUE;
    *granularity = (size_t)GCL_VMM_GRAN;
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuMemAddressReserve(CUdeviceptr *ptr, size_t size, size_t alignment, CUdeviceptr addr, unsigned long long flags) {
    (void)alignment; (void)addr; (void)flags;
    if (!ptr || !size || !g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    size_t asz = (size + (size_t)GCL_VMM_GRAN - 1) & ~((size_t)GCL_VMM_GRAN - 1);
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
    if (slot < 0) {
        uint64_t fhdr[8] = { GCL6_MAGIC, GCL6_OP_VMM_FREE_VA, rep[2], (uint64_t)asz, 0,0,0,0 };
        uint64_t frep[8] = {0};
        pkt.hdr_ptr = (uint64_t)(uintptr_t)fhdr; pkt.rep_ptr = (uint64_t)(uintptr_t)frep;
        gcl_ioctl(g_devs[dev].h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL);
        LeaveCriticalSection(&g_cs);
        return CUDA_ERROR_OUT_OF_MEMORY;
    }
    g_bufs[slot] = (gcl_drv_buf){ (uint32_t)rep[3], rep[2], asz, dev, 1, 1 };
    *ptr = (CUdeviceptr)rep[2];
    LeaveCriticalSection(&g_cs);
    return CUDA_SUCCESS;
}

static void vmm_release_phys_locked(int ps) {
    if (ps < 0 || ps >= GCL_MAX_VMM_PHYS || !g_vmm_phys[ps].used) return;
    g_vmm_phys[ps].refcount--;
    if (g_vmm_phys[ps].refcount <= 0) {
        drv_req(g_devs[g_vmm_phys[ps].dev].h, GCL6_OP_VMM_FREE_PHYS, g_vmm_phys[ps].drv_handle, 0, NULL, 0, NULL, NULL);
        memset(&g_vmm_phys[ps], 0, sizeof(g_vmm_phys[ps]));
    }
}

DLLEXPORT CUresult cuMemAddressFree(CUdeviceptr ptr, size_t size) {
    if (!ptr) return CUDA_SUCCESS;
    EnterCriticalSection(&g_cs);
    int dev = g_cur_dev;
    int found = 0;
    size_t asz = (size + (size_t)GCL_VMM_GRAN - 1) & ~((size_t)GCL_VMM_GRAN - 1);
    for (int i = 0; i < GCL_MAX_BUFS; i++) {
        if (g_bufs[i].used && g_bufs[i].is_vmm && g_bufs[i].va == (uint64_t)ptr) {
            dev = g_bufs[i].dev;
            if (!asz) asz = g_bufs[i].len;
            if (g_last_buf == &g_bufs[i]) g_last_buf = NULL;
            g_bufs[i].used = 0;
            g_bufs[i].is_vmm = 0;
            found = 1;
            break;
        }
    }
    if (found) {
        if (g_devs[dev].nbatch) flush_dev_batch(dev);
        for (int i = 0; i < GCL_MAX_VMM_MAPS; i++) {
            if (g_vmm_maps[i].used && g_vmm_maps[i].dev == dev &&
                g_vmm_maps[i].va >= (uint64_t)ptr && g_vmm_maps[i].va < (uint64_t)ptr + asz) {
                int ps = g_vmm_maps[i].phys_slot;
                g_vmm_maps[i].used = 0;
                vmm_release_phys_locked(ps);
            }
        }
        drv_req(g_devs[dev].h, GCL6_OP_VMM_FREE_VA, (uint64_t)ptr, (uint64_t)asz, NULL, 0, NULL, NULL);
    }
    LeaveCriticalSection(&g_cs);
    return found ? CUDA_SUCCESS : CUDA_ERROR_INVALID_VALUE;
}

DLLEXPORT CUresult cuMemCreate(uint64_t *handle, size_t size, const void *prop, unsigned long long flags) {
    (void)flags;
    if (!handle || !size || !prop || !g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    if ((size % (size_t)GCL_VMM_GRAN) != 0) return CUDA_ERROR_INVALID_VALUE;
    /* CUmemAllocationProp: +0x00 type(4), +0x04 reqHandleTypes(4), +0x08 loc.type(4), +0x0c loc.id(4) */
    const uint32_t *pp = (const uint32_t *)prop;
    int dev = (pp[2] == 1U && (int)pp[3] >= 0 && (int)pp[3] < g_ndevs) ? (int)pp[3] : g_cur_dev;
    EnterCriticalSection(&g_cs);
    int slot = -1;
    for (int i = 0; i < GCL_MAX_VMM_PHYS; i++) {
        if (!g_vmm_phys[i].used) { slot = i; break; }
    }
    if (slot < 0) { LeaveCriticalSection(&g_cs); return CUDA_ERROR_OUT_OF_MEMORY; }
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
    g_vmm_phys[slot].used = 1;
    g_vmm_phys[slot].dev = dev;
    g_vmm_phys[slot].refcount = 1;
    g_vmm_phys[slot].drv_handle = rep[2];
    g_vmm_phys[slot].phys_pa = rep[3];
    g_vmm_phys[slot].size = size;
    g_vmm_phys[slot].alloc_type = pp[0];
    g_vmm_phys[slot].handle_types = pp[1];
    *handle = (uint64_t)(slot + 1);
    LeaveCriticalSection(&g_cs);
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuMemRelease(uint64_t handle) {
    if (!handle || handle > GCL_MAX_VMM_PHYS) return CUDA_ERROR_INVALID_VALUE;
    EnterCriticalSection(&g_cs);
    int ps = (int)(handle - 1);
    if (!g_vmm_phys[ps].used) { LeaveCriticalSection(&g_cs); return CUDA_ERROR_INVALID_VALUE; }
    vmm_release_phys_locked(ps);
    LeaveCriticalSection(&g_cs);
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuMemMap(CUdeviceptr ptr, size_t size, size_t offset, uint64_t handle, unsigned long long flags) {
    (void)flags;
    if (!ptr || !size || !handle || handle > GCL_MAX_VMM_PHYS) return CUDA_ERROR_INVALID_VALUE;
    EnterCriticalSection(&g_cs);
    int ps = (int)(handle - 1);
    if (!g_vmm_phys[ps].used || offset + size > g_vmm_phys[ps].size || offset + size < offset) {
        LeaveCriticalSection(&g_cs);
        return CUDA_ERROR_INVALID_VALUE;
    }
    int ms = -1;
    for (int i = 0; i < GCL_MAX_VMM_MAPS; i++) {
        if (!g_vmm_maps[i].used) { ms = i; break; }
    }
    if (ms < 0) { LeaveCriticalSection(&g_cs); return CUDA_ERROR_OUT_OF_MEMORY; }
    int dev = g_vmm_phys[ps].dev;
    if (g_devs[dev].nbatch) flush_dev_batch(dev);
    uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_VMM_MAP, (uint64_t)ptr, g_vmm_phys[ps].phys_pa + (uint64_t)offset, (uint64_t)size, 0,0,0 };
    uint64_t rep[8] = {0};
    GCL6_REQ_PKT pkt = {0};
    DWORD ret = 0;
    pkt.hdr_ptr = (uint64_t)(uintptr_t)hdr; pkt.hdr_bytes = sizeof(hdr);
    pkt.rep_ptr = (uint64_t)(uintptr_t)rep; pkt.rep_bytes = sizeof(rep);
    if (!gcl_ioctl(g_devs[dev].h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL) || !rep[2]) {
        LeaveCriticalSection(&g_cs);
        return CUDA_ERROR_UNKNOWN;
    }
    g_vmm_phys[ps].refcount++;
    g_vmm_maps[ms] = (gcl_vmm_map){ 1, dev, ps, (uint64_t)ptr, size, offset, 3U, (dev >= 0 && dev < 64) ? (1ULL << dev) : 1ULL, 0ULL };
    g_devs[dev].um_dirty = 1;
    LeaveCriticalSection(&g_cs);
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuMemUnmap(CUdeviceptr ptr, size_t size) {
    if (!ptr || !size) return CUDA_ERROR_INVALID_VALUE;
    EnterCriticalSection(&g_cs);
    int dev = g_cur_dev;
    for (int i = 0; i < GCL_MAX_VMM_MAPS; i++) {
        if (g_vmm_maps[i].used && g_vmm_maps[i].va < (uint64_t)ptr + size &&
            g_vmm_maps[i].va + g_vmm_maps[i].size > (uint64_t)ptr) {
            dev = g_vmm_maps[i].dev;
            break;
        }
    }
    if (g_devs[dev].nbatch) flush_dev_batch(dev);
    uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_VMM_UNMAP, (uint64_t)ptr, (uint64_t)size, 0,0,0,0 };
    uint64_t rep[8] = {0};
    GCL6_REQ_PKT pkt = {0};
    DWORD ret = 0;
    pkt.hdr_ptr = (uint64_t)(uintptr_t)hdr; pkt.hdr_bytes = sizeof(hdr);
    pkt.rep_ptr = (uint64_t)(uintptr_t)rep; pkt.rep_bytes = sizeof(rep);
    gcl_ioctl(g_devs[dev].h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL);
    for (int i = 0; i < GCL_MAX_VMM_MAPS; i++) {
        if (g_vmm_maps[i].used && g_vmm_maps[i].va < (uint64_t)ptr + size &&
            g_vmm_maps[i].va + g_vmm_maps[i].size > (uint64_t)ptr) {
            int ps = g_vmm_maps[i].phys_slot;
            g_vmm_maps[i].used = 0;
            vmm_release_phys_locked(ps);
        }
    }
    g_devs[dev].um_dirty = 1;
    LeaveCriticalSection(&g_cs);
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuMemSetAccess(CUdeviceptr ptr, size_t size, const void *desc, size_t count) {
    if (!ptr || !size || (count && !desc)) return CUDA_ERROR_INVALID_VALUE;
    EnterCriticalSection(&g_cs);
    for (int i = 0; i < GCL_MAX_VMM_MAPS; i++) {
        if (g_vmm_maps[i].used && g_vmm_maps[i].va < (uint64_t)ptr + size &&
            g_vmm_maps[i].va + g_vmm_maps[i].size > (uint64_t)ptr) {
            for (size_t k = 0; k < count; k++) {
                const uint32_t *d = (const uint32_t *)desc + k * 3U;
                int dev_id = (int)d[1];
                unsigned int fl = d[2];
                if (dev_id >= 0 && dev_id < 64) {
                    uint64_t bit = 1ULL << (unsigned)dev_id;
                    g_vmm_maps[i].rw_mask &= ~bit;
                    g_vmm_maps[i].ro_mask &= ~bit;
                    if (fl == 3U) g_vmm_maps[i].rw_mask |= bit;
                    else if (fl == 1U) g_vmm_maps[i].ro_mask |= bit;
                    if (dev_id == g_vmm_maps[i].dev) g_vmm_maps[i].access_flags = fl;
                }
            }
        }
    }
    LeaveCriticalSection(&g_cs);
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuMemGetAccess(unsigned long long *flags, const void *location, CUdeviceptr ptr) {
    if (!flags) return CUDA_ERROR_INVALID_VALUE;
    *flags = 0;
    int loc_dev = location ? (int)((const uint32_t *)location)[1] : g_cur_dev;
    EnterCriticalSection(&g_cs);
    for (int i = 0; i < GCL_MAX_VMM_MAPS; i++) {
        if (g_vmm_maps[i].used && (uint64_t)ptr >= g_vmm_maps[i].va &&
            (uint64_t)ptr < g_vmm_maps[i].va + g_vmm_maps[i].size) {
            if (loc_dev >= 0 && loc_dev < 64) {
                uint64_t bit = 1ULL << (unsigned)loc_dev;
                if (g_vmm_maps[i].rw_mask & bit) *flags = 3ULL;
                else if (g_vmm_maps[i].ro_mask & bit) *flags = 1ULL;
                else *flags = 0ULL;
            } else {
                *flags = g_vmm_maps[i].access_flags;
            }
            break;
        }
    }
    LeaveCriticalSection(&g_cs);
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuMemRetainAllocationHandle(uint64_t *handle, void *addr) {
    if (!handle || !addr) return CUDA_ERROR_INVALID_VALUE;
    uint64_t va = (uint64_t)(uintptr_t)addr;
    EnterCriticalSection(&g_cs);
    for (int i = 0; i < GCL_MAX_VMM_MAPS; i++) {
        if (g_vmm_maps[i].used && va >= g_vmm_maps[i].va && va < g_vmm_maps[i].va + g_vmm_maps[i].size) {
            int ps = g_vmm_maps[i].phys_slot;
            g_vmm_phys[ps].refcount++;
            *handle = (uint64_t)(ps + 1);
            LeaveCriticalSection(&g_cs);
            return CUDA_SUCCESS;
        }
    }
    LeaveCriticalSection(&g_cs);
    return CUDA_ERROR_INVALID_VALUE;
}

DLLEXPORT CUresult cuMemGetAllocationPropertiesFromHandle(void *prop, uint64_t handle) {
    if (!prop || !handle || handle > GCL_MAX_VMM_PHYS) return CUDA_ERROR_INVALID_VALUE;
    EnterCriticalSection(&g_cs);
    int ps = (int)(handle - 1);
    if (!g_vmm_phys[ps].used) { LeaveCriticalSection(&g_cs); return CUDA_ERROR_INVALID_VALUE; }
    memset(prop, 0, 32);
    uint32_t *pp = (uint32_t *)prop;
    pp[0] = g_vmm_phys[ps].alloc_type ? g_vmm_phys[ps].alloc_type : 1U;
    pp[1] = g_vmm_phys[ps].handle_types;
    pp[2] = 1U; /* CU_MEM_LOCATION_TYPE_DEVICE */
    pp[3] = (uint32_t)g_vmm_phys[ps].dev;
    LeaveCriticalSection(&g_cs);
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuMemHostRegister_v2(void *p, size_t bytesize, unsigned int flags) {
    if (!p || !bytesize || !g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    uint64_t gpu_va = 0;
    uint64_t cached = ((flags & 0x08U) != 0) ? (1ULL << 63) : 0ULL;
    int dev = g_cur_dev;
    EnterCriticalSection(&g_cs);
    if (find_uva_va(p, bytesize, dev)) {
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
        LeaveCriticalSection(&g_cs);
        fprintf(stderr, "[nvcuda] PIN_UVA fail p=%p len=%zu rc=%d\n", p, bytesize, rc);
        fflush(stderr);
        return CUDA_ERROR_OUT_OF_MEMORY;
    }
    g_uva[slot] = (gcl_uva_pin){ p, bytesize, gpu_va, dev, 1 };
    LeaveCriticalSection(&g_cs);
    if (getenv("GCL6_LOG_UVA")) {
        fprintf(stderr, "[UVA-REG] slot=%d p=%p len=%zu flags=0x%x -> 0x%llx\n", slot, p, bytesize, flags, (unsigned long long)gpu_va);
        fflush(stderr);
    }
    NLOG("[nvcuda] PIN_UVA ok p=%p len=%zu MiB -> 0x%llx\n",
         p, bytesize >> 20, (unsigned long long)gpu_va);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemHostUnregister(void *p) {
    if (!p) return CUDA_SUCCESS;
    EnterCriticalSection(&g_cs);
    for (int i = 0; i < GCL_MAX_UVA_PINS; i++) {
        if (g_uva[i].used && g_uva[i].host == p) {
            drv_req(g_devs[g_uva[i].dev].h, GCL6_OP_UNPIN_UVA, g_uva[i].gpu_va, 0, NULL, 0, NULL, NULL);
            g_uva[i].used = 0;
            break;
        }
    }
    LeaveCriticalSection(&g_cs);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemHostGetDevicePointer_v2(CUdeviceptr *pdptr, void *p, unsigned int flags) {
    (void)flags;
    if (!pdptr) return CUDA_ERROR_INVALID_VALUE;
    if (!p) { *pdptr = 0; return CUDA_SUCCESS; }
    uintptr_t u = (uintptr_t)p;
    EnterCriticalSection(&g_cs);
    for (int i = 0; i < GCL_MAX_UVA_PINS; i++) {
        if (g_uva[i].used) {
            uintptr_t b = (uintptr_t)g_uva[i].host;
            if (u >= b && u < b + g_uva[i].len) {
                *pdptr = g_uva[i].gpu_va + (u - b);
                LeaveCriticalSection(&g_cs);
                return CUDA_SUCCESS;
            }
        }
    }
    LeaveCriticalSection(&g_cs);
    if (getenv("GCL6_LOG_UVA")) {
        fprintf(stderr, "[UVA-GDP-MISS] p=%p flags=0x%x\n", p, flags);
        fflush(stderr);
    }
    *pdptr = (CUdeviceptr)u;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemGetAddressRange_v2(CUdeviceptr *pbase, size_t *psize, CUdeviceptr dptr) {
    uint64_t off = 0;
    gcl_drv_buf *b = find_buf_dev(dptr, -1, &off);
    if (!b) return CUDA_ERROR_NOT_FOUND;
    if (pbase) *pbase = b->va;
    if (psize) *psize = b->len;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuFuncGetAttribute(int *pi, int attrib, CUfunction hfunc) {
    if (!pi || !hfunc) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_func *fn = (gcl_drv_func *)hfunc;
    switch (attrib) {
        case 0: *pi = 1024; break;               /* MAX_THREADS_PER_BLOCK */
        case 1: *pi = (int)fn->shmem; break;     /* SHARED_SIZE_BYTES */
        case 2: *pi = 0; break;                  /* CONST_SIZE_BYTES */
        case 3: *pi = (int)fn->lmem; break;      /* LOCAL_SIZE_BYTES */
        case 4: *pi = (int)fn->regs; break;      /* NUM_REGS */
        case 5: *pi = 86; break;                 /* PTX_VERSION */
        case 6: *pi = 86; break;                 /* BINARY_VERSION */
        case 7: *pi = fn->cache_cfg; break;      /* CACHE_MODE_CA */
        case 8: *pi = (int)fn->max_dyn_smem; break; /* MAX_DYNAMIC_SHARED_SIZE_BYTES */
        case 9: *pi = fn->smem_carveout; break; /* PREFERRED_SHARED_MEMORY_CARVEOUT */
        case 10: *pi = 0; break;                 /* CLUSTER_SIZE_MUST_BE_SET */
        case 11: *pi = 0; break;                 /* REQUIRED_CLUSTER_WIDTH */
        case 12: *pi = 0; break;                 /* REQUIRED_CLUSTER_HEIGHT */
        case 13: *pi = 0; break;                 /* REQUIRED_CLUSTER_DEPTH */
        case 14: *pi = 1; break;                 /* NON_PORTABLE_CLUSTER_SIZE_ALLOWED */
        case 15: *pi = 0; break;                 /* CLUSTER_SCHEDULING_POLICY_PREFERENCE */
        default: *pi = 0; break;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuFuncSetAttribute(CUfunction hfunc, int attrib, int value) {
    if (!hfunc) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_func *fn = (gcl_drv_func *)hfunc;
    switch (attrib) {
        case 8: /* MAX_DYNAMIC_SHARED_SIZE_BYTES */
        {
            int dev = (fn->dev >= 0 && fn->dev < g_ndevs) ? fn->dev : 0;
            int max_opt = (g_devs[dev].max_smem_optin > 0) ? g_devs[dev].max_smem_optin : 65536;
            if (value < 0 || value > max_opt) return CUDA_ERROR_INVALID_VALUE;
        }
            fn->max_dyn_smem = (uint32_t)value;
            break;
        case 9: /* PREFERRED_SHARED_MEMORY_CARVEOUT */
            if (value < -1 || value > 100) return CUDA_ERROR_INVALID_VALUE;
            fn->smem_carveout = value;
            break;
        default:
            break;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuFuncSetCacheConfig(CUfunction hfunc, int config) {
    if (!hfunc) return CUDA_ERROR_INVALID_VALUE;
    ((gcl_drv_func *)hfunc)->cache_cfg = config;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuFuncSetSharedMemConfig(CUfunction hfunc, int config) {
    if (!hfunc) return CUDA_ERROR_INVALID_VALUE;
    ((gcl_drv_func *)hfunc)->shmem_cfg = config;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemcpy(CUdeviceptr dst, CUdeviceptr src, size_t n) {
    uint64_t os = 0, od = 0;
    gcl_drv_buf *bs = find_buf_dev(src, -1, &os);
    gcl_drv_buf *bd = find_buf_dev(dst, -1, &od);
    if (bs && bd) return cuMemcpyDtoD_v2(dst, src, n);
    if (bd && !bs) return cuMemcpyHtoD_v2(dst, (const void *)(uintptr_t)src, n);
    if (bs && !bd) return cuMemcpyDtoH_v2((void *)(uintptr_t)dst, src, n);
    memcpy((void *)(uintptr_t)dst, (const void *)(uintptr_t)src, n);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemcpyAsync(CUdeviceptr dst, CUdeviceptr src, size_t n, CUstream st) {
    if (g_capturing) {
        if (!n) return CUDA_SUCCESS;
        uint64_t os = 0, od = 0;
        gcl_drv_buf *bs = find_buf_dev(src, -1, &os);
        gcl_drv_buf *bd = find_buf_dev(dst, -1, &od);
        if (bs && bd) {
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
    gcl_drv_buf *b = find_buf_dev(ptr, -1, &off);
    switch (attrib) {
        case 2: /* MEMORY_TYPE: 2=DEVICE, 1=HOST */
            *(int *)data = b ? 2 : 1;
            break;
        case 3: /* DEVICE_POINTER */
            *(CUdeviceptr *)data = ptr;
            break;
        case 4: /* HOST_POINTER */
            *(void **)data = b ? NULL : (void *)(uintptr_t)ptr;
            break;
        case 8: /* DEVICE_ORDINAL */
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

typedef struct {
    int dev;
    uint64_t release_threshold;
    uint64_t reserved_cur;
    uint64_t used_cur;
} gcl_mem_pool;

static gcl_mem_pool g_default_pools[GCL_MAX_DEVS];
static gcl_mem_pool *g_cur_pools[GCL_MAX_DEVS] = { NULL };

static gcl_mem_pool *ensure_default_pool(int dev) {
    gcl_mem_pool *p = &g_default_pools[dev];
    p->dev = dev;
    if (!g_cur_pools[dev]) g_cur_pools[dev] = p;
    return p;
}

DLLEXPORT CUresult cuDeviceGetDefaultMemPool(CUmemoryPool *pool_out, CUdevice dev) {
    if (!pool_out || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    *pool_out = ensure_default_pool(dev);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceGetMemPool(CUmemoryPool *pool_out, CUdevice dev) {
    if (!pool_out || dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    ensure_default_pool(dev);
    *pool_out = g_cur_pools[dev];
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDeviceSetMemPool(CUdevice dev, CUmemoryPool pool) {
    if (dev < 0 || dev >= g_ndevs || !pool) return CUDA_ERROR_INVALID_VALUE;
    g_cur_pools[dev] = (gcl_mem_pool *)pool;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemPoolCreate(CUmemoryPool *pool_out, const void *poolProps) {
    (void)poolProps;
    if (!pool_out) return CUDA_ERROR_INVALID_VALUE;
    gcl_mem_pool *p = (gcl_mem_pool *)calloc(1, sizeof(*p));
    if (!p) return CUDA_ERROR_OUT_OF_MEMORY;
    p->dev = g_cur_dev;
    *pool_out = p;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemPoolDestroy(CUmemoryPool pool) {
    if (!pool) return CUDA_ERROR_INVALID_VALUE;
    for (int i = 0; i < GCL_MAX_DEVS; i++) {
        if (pool == &g_default_pools[i]) return CUDA_SUCCESS;
    }
    free(pool);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemPoolTrimTo(CUmemoryPool pool, size_t minBytesToKeep) {
    (void)pool; (void)minBytesToKeep;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemPoolSetAttribute(CUmemoryPool pool, int attr, void *value) {
    if (!pool || !value) return CUDA_ERROR_INVALID_VALUE;
    if (attr == 4) ((gcl_mem_pool *)pool)->release_threshold = *(uint64_t *)value;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemPoolGetAttribute(CUmemoryPool pool, int attr, void *value) {
    if (!pool || !value) return CUDA_ERROR_INVALID_VALUE;
    gcl_mem_pool *p = (gcl_mem_pool *)pool;
    if (attr == 4) *(uint64_t *)value = p->release_threshold;
    else if (attr == 5 || attr == 6) *(uint64_t *)value = p->reserved_cur;
    else if (attr == 7 || attr == 8) *(uint64_t *)value = p->used_cur;
    else *(uint64_t *)value = 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemAllocAsync(CUdeviceptr *dptr, size_t bytesize, CUstream hStream) {
    (void)hStream;
    return cuMemAlloc_v2(dptr, bytesize);
}
DLLEXPORT CUresult cuMemAllocFromPoolAsync(CUdeviceptr *dptr, size_t bytesize, CUmemoryPool pool, CUstream hStream) {
    (void)pool; (void)hStream;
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
    uint8_t kind; /* 0=kernel, 1=D2D, 2=D2H, 3=H2D, 4=MEMSET_D8, 5=HOST_FUNC (uc=1:stream cb), 6=EMPTY, 7=MEMSET_D16, 8=MEMSET_D32, 9=EVENT_RECORD, 10=EVENT_WAIT, 14=MEMCPY_2D */
    uint8_t uc;
    uint8_t flags;     /* bit 0: owned heap buffer at src (free on destroy/overwrite) */
    uint8_t orig_kind; /* non-zero if fused/elided from original aux kind (1 or 14) */
    uint32_t val32;
    uint64_t dst;
    uint64_t src;
    size_t len;
    uint32_t sp, dp, w, h;
} gcl_graph_aux;
#define GCL_AUX_FLAG_OWNED_SRC 0x01U
typedef struct gcl_graph_s {
    int dev;
    uint32_t count;
    gcl_graph_meta *meta;
    gcl_drv_func *node_fn[GCL_MAX_GRAPH_NODES];
    unsigned int node_dyn_shmem[GCL_MAX_GRAPH_NODES];
    void *node_param_ptrs[GCL_MAX_GRAPH_NODES][64];
    uint32_t node_seg_start[GCL_MAX_GRAPH_NODES];
    uint8_t node_stream[GCL_MAX_GRAPH_NODES];
    int32_t node_max_xdep[GCL_MAX_GRAPH_NODES];
    uint8_t seg_dirty[GCL_MAX_GRAPH_NODES];
    gcl_graph_aux aux[GCL_MAX_GRAPH_NODES];
    uint32_t seg_handle[GCL_MAX_GRAPH_NODES];
    uint32_t seg_len[GCL_MAX_GRAPH_NODES];
    GCL6_LAUNCH_EX nodes[GCL_MAX_GRAPH_NODES];
} gcl_graph;

static __declspec(thread) gcl_graph *g_cap_graph = NULL;
static __declspec(thread) int g_cap_owns_graph = 0;

static void gcl_aux_free_owned(gcl_graph_aux *a) {
    if (a && (a->flags & GCL_AUX_FLAG_OWNED_SRC)) {
        if (a->src) free((void *)(uintptr_t)a->src);
        a->src = 0ULL;
        a->flags &= (uint8_t)~GCL_AUX_FLAG_OWNED_SRC;
    }
}

static int gcl_aux_dup_src(gcl_graph_aux *dst, const gcl_graph_aux *src) {
    *dst = *src;
    if ((src->flags & GCL_AUX_FLAG_OWNED_SRC) && src->src) {
        size_t bytes = (src->kind == 14) ? ((size_t)src->w * (size_t)src->h) : src->len;
        if (bytes) {
            void *copy = malloc(bytes);
            if (!copy) {
                dst->src = 0ULL;
                dst->flags &= (uint8_t)~GCL_AUX_FLAG_OWNED_SRC;
                return -1;
            }
            memcpy(copy, (const void *)(uintptr_t)src->src, bytes);
            dst->src = (uint64_t)(uintptr_t)copy;
        } else {
            dst->flags &= (uint8_t)~GCL_AUX_FLAG_OWNED_SRC;
        }
    } else {
        dst->flags &= (uint8_t)~GCL_AUX_FLAG_OWNED_SRC;
    }
    return 0;
}

static void gcl_graph_free_aux_owned(gcl_graph *g) {
    if (!g) return;
    for (uint32_t i = 0; i < g->count; i++) gcl_aux_free_owned(&g->aux[i]);
}

static void gcl_exec_invalidate_seg(gcl_graph *ex, uint32_t idx) {
    if (!ex || idx >= ex->count) return;
    uint32_t ss = ex->node_seg_start[idx];
    if (ss != 0xFFFFFFFFU && ss < ex->count) {
        if (ex->seg_handle[ss] && ex->dev >= 0 && ex->dev < g_ndevs) {
            drv_req(g_devs[ex->dev].h, GCL6_OP_GRAPH_DESTROY, (uint64_t)ex->seg_handle[ss], 0, NULL, 0, NULL, NULL);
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
}

static void gcl_cap_record_stream_node(uint32_t idx, CUstream hStream) {
    uint8_t si = gcl_cap_track_stream(hStream);
    if (idx < 4096) g_cap_node_sidx[idx] = si;
    g_cap_graph->node_seg_start[idx] = 0xFFFFFFFFU;
    g_cap_graph->node_stream[idx] = si;
    g_cap_graph->node_max_xdep[idx] = g_cap_stream_xdep[si];
    g_cap_stream_last[si] = (int32_t)idx;
    g_cap_stream_xdep[si] = -1;
}

static void gcl_capture_push(const GCL6_LAUNCH_EX *ex, gcl_drv_func *fn, unsigned int dyn_shmem, int dev, CUstream hStream) {
    if (!g_cap_graph || g_cap_graph->count >= GCL_MAX_GRAPH_NODES) return;
    uint32_t idx = g_cap_graph->count++;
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
static void gcl_capture_push_aux(uint8_t kind, uint8_t uc, uint64_t dst, uint64_t src, size_t len, int dev, CUstream hStream) {
    if (!g_cap_graph || g_cap_graph->count >= GCL_MAX_GRAPH_NODES) return;
    uint32_t idx = g_cap_graph->count++;
    g_cap_graph->dev = dev;
    gcl_graph_aux *a = &g_cap_graph->aux[idx];
    memset(a, 0, sizeof(*a));
    a->kind = kind; a->uc = uc; a->dst = dst; a->src = src; a->len = len;
    gcl_cap_record_stream_node(idx, hStream);
    if (g_cap_graph->meta) {
        g_cap_graph->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g_cap_graph };
    }
}
static void gcl_capture_push_aux32(uint8_t kind, uint32_t val32, uint64_t dst, uint64_t src, size_t len, int dev, CUstream hStream) {
    if (!g_cap_graph || g_cap_graph->count >= GCL_MAX_GRAPH_NODES) return;
    uint32_t idx = g_cap_graph->count++;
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
    if (!g_cap_graph || g_cap_graph->count >= GCL_MAX_GRAPH_NODES) return;
    uint32_t idx = g_cap_graph->count++;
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
static CUresult gcl_capture_push_h2d_snapshot(uint64_t dst, const void *src, size_t len, int dev, CUstream hStream) {
    if (!g_cap_graph || g_cap_graph->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    uint64_t src_val = (uint64_t)(uintptr_t)src;
    uint8_t flags = 0U;
    if (src && len > 0 && len <= (64ULL * 1024ULL * 1024ULL)) {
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

static CUresult gcl_apply_kernel_node_params(gcl_graph *g, uint32_t idx, const void *nodeParams, int is_v2) {
    if (!g || idx >= g->count || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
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
    CUfunction target = p->func ? p->func : (is_v2 ? p->kern : NULL);
    if (!target) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_func *fn = (gcl_drv_func *)target;
    int dev = (g->dev >= 0 && g->dev < g_ndevs) ? g->dev : ((g_cur_dev >= 0 && g_cur_dev < g_ndevs) ? g_cur_dev : fn->dev);
    if (dev < 0 || dev >= g_ndevs) dev = 0;
    CUresult lrc = ensure_prog_loaded_dev(fn, dev);
    if (lrc != CUDA_SUCCESS) return lrc;
    GCL6_LAUNCH_EX tmp;
    memset(&tmp, 0, sizeof(tmp));
    tmp.magic = GCL6_MAGIC;
    tmp.grid[0] = p->gridDimX; tmp.grid[1] = p->gridDimY; tmp.grid[2] = p->gridDimZ;
    tmp.block[0] = p->blockDimX; tmp.block[1] = p->blockDimY; tmp.block[2] = p->blockDimZ;
    tmp.shared_bytes = fn->shmem + p->sharedMemBytes;
    tmp.regs = gcl_pack_launch_regs(fn, tmp.shared_bytes);
    tmp.lmem_bytes = fn->lmem;
    tmp.prog_id = fn->prog_id_dev[dev];
    tmp.param_bytes = fn->param_bytes;
    if (p->kernelParams) {
        for (int i = 0; i < fn->nparams; ++i) {
            if (fn->kp[i].off + fn->kp[i].sz <= 4096 && p->kernelParams[fn->kp[i].ord]) {
                memcpy(tmp.params + fn->kp[i].off, p->kernelParams[fn->kp[i].ord], fn->kp[i].sz);
            }
        }
    } else if (p->extra) {
        void *buf = NULL; size_t sz = 0;
        for (int i = 0; p->extra[i] != NULL; ++i) {
            uintptr_t tag = (uintptr_t)p->extra[i];
            if (tag == 1) buf = p->extra[++i];
            else if (tag == 2) sz = *(size_t *)p->extra[++i];
        }
        if (buf && sz > 0) {
            if (sz > 4096) sz = 4096;
            memcpy(tmp.params, buf, sz);
            tmp.param_bytes = (uint32_t)sz;
        }
    }
    tmp.rep[3] = g->nodes[idx].rep[3];
    g->nodes[idx] = tmp;
    g->node_fn[idx] = fn;
    g->node_dyn_shmem[idx] = p->sharedMemBytes;
    g->aux[idx].kind = 0;
    if (g->node_seg_start[idx] != 0xFFFFFFFFU) {
        g->seg_dirty[g->node_seg_start[idx]] = 1;
    }
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuGraphCreate(CUgraph *phGraph, unsigned int flags) {
    (void)flags;
    if (!phGraph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)calloc(1, sizeof(*g));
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
    (void)deps; (void)ndeps;
    if (!hGraph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (g->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    uint32_t idx = g->count++;
    g->aux[idx].kind = 6;
    g->node_seg_start[idx] = 0xFFFFFFFFU;
    g->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g };
    if (phGraphNode) *phGraphNode = (CUgraphNode)&g->meta->refs[idx];
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphAddHostNode(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps, const void *nodeParams) {
    (void)deps; (void)ndeps;
    if (!hGraph || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (g->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    const struct { void *fn; void *userData; } *p = nodeParams;
    uint32_t idx = g->count++;
    g->aux[idx].kind = 5;
    g->aux[idx].dst = (uint64_t)(uintptr_t)p->fn;
    g->aux[idx].src = (uint64_t)(uintptr_t)p->userData;
    g->node_seg_start[idx] = 0xFFFFFFFFU;
    g->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g };
    if (phGraphNode) *phGraphNode = (CUgraphNode)&g->meta->refs[idx];
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphAddKernelNode(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps, const void *nodeParams) {
    (void)deps; (void)ndeps;
    if (!hGraph || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (g->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    uint32_t idx = g->count++;
    g->node_seg_start[idx] = 0xFFFFFFFFU;
    CUresult r = gcl_apply_kernel_node_params(g, idx, nodeParams, 0);
    if (r != CUDA_SUCCESS) { g->count--; return r; }
    g->dev = g->node_fn[idx]->dev;
    g->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g };
    if (phGraphNode) *phGraphNode = (CUgraphNode)&g->meta->refs[idx];
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphInstantiate(CUgraphExec *phGraphExec, CUgraph hGraph, unsigned long long flags) {
    (void)flags;
    if (!phGraphExec || !hGraph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *src = (gcl_graph *)hGraph;
    gcl_graph *ex = (gcl_graph *)malloc(sizeof(*ex));
    if (!ex) return CUDA_ERROR_OUT_OF_MEMORY;
    *ex = *src;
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
    memset(ex->node_seg_start, 0xFF, sizeof(ex->node_seg_start));
    {
        const char *tc = getenv("GCL6_TRUNC_COUNT");
        if (tc) {
            uint32_t match_c = 0, lim_c = 0;
            if (sscanf(tc, "%u:%u", &match_c, &lim_c) == 2 && ex->count == match_c && lim_c < ex->count) {
                fprintf(stderr, "[TRUNC] count %u -> %u\n", ex->count, lim_c);
                fflush(stderr);
                for (uint32_t j = lim_c; j < ex->count; j++) gcl_aux_free_owned(&ex->aux[j]);
                ex->count = lim_c;
            }
        }
    }
    if (!getenv("GCL6_NO_VRAM_GRAPH") && ex->count >= 2 && ex->dev >= 0 && ex->dev < g_ndevs && g_devs[ex->dev].hw_ready) {
        gcl_drv_dev *dc = &g_devs[ex->dev];
        /* Fuse 16-byte-aligned same-device D2D aux nodes directly into the VRAM graph! */
        for (uint32_t i = 0; i < ex->count; i++) {
            if (ex->aux[i].kind == 1 && ex->aux[i].len >= 16 &&
                (ex->aux[i].len & 15) == 0 && (ex->aux[i].src & 15) == 0 && (ex->aux[i].dst & 15) == 0) {
                uint64_t sVa = ex->aux[i].src, dVa = ex->aux[i].dst;
                uint64_t n = (uint64_t)ex->aux[i].len;
                uint64_t nVec = n / 16ULL;
                uint64_t so = 0, doff = 0;
                gcl_drv_buf *bs = find_buf_dev(sVa, ex->dev, &so);
                gcl_drv_buf *bd = find_buf_dev(dVa, ex->dev, &doff);
                int same_dev = (bs && bd && bs->dev == ex->dev && bd->dev == ex->dev);
                int no_ovf = (sVa <= UINT64_MAX - n && dVa <= UINT64_MAX - n);
                int overlap = (!no_ovf) || (dVa != sVa && dVa < sVa + n && sVa < dVa + n);
                if (same_dev && nVec <= 0xFFFFFFFFULL && !overlap) {
                    if (dVa == sVa) {
                        ex->aux[i].orig_kind = 1;
                        ex->aux[i].kind = 6; /* Safe no-op self-copy */
                    } else {
                        GCL6_LAUNCH_EX *nx = &ex->nodes[i];
                        uint32_t blocks = (uint32_t)((nVec + 255ULL) / 256ULL);
                        uint32_t n32 = (uint32_t)nVec;
                        if (blocks > 4096U) blocks = 4096U;
                        if (blocks == 0U) blocks = 1U;
                        memset(nx, 0, sizeof(*nx));
                        nx->magic = GCL6_MAGIC;
                        nx->grid[0] = blocks; nx->grid[1] = 1U; nx->grid[2] = 1U;
                        nx->block[0] = 256U; nx->block[1] = 1U; nx->block[2] = 1U;
                        nx->prog_id = 0xFFFFU;
                        nx->param_bytes = 20U;
                        memcpy(nx->params + 0, &sVa, 8);
                        memcpy(nx->params + 8, &dVa, 8);
                        memcpy(nx->params + 16, &n32, 4);
                        ex->aux[i].orig_kind = 1;
                        ex->aux[i].kind = 0;
                    }
                }
            } else if (ex->aux[i].kind == 14 && ex->aux[i].uc == 0x22 && ex->aux[i].w && ex->aux[i].h) {
                uint64_t sVa = ex->aux[i].src, dVa = ex->aux[i].dst;
                uint32_t sp = ex->aux[i].sp, dp = ex->aux[i].dp, w = ex->aux[i].w, h = ex->aux[i].h;
                uint64_t so = 0, doff = 0;
                gcl_drv_buf *bs = find_buf_dev(sVa, ex->dev, &so);
                gcl_drv_buf *bd = find_buf_dev(dVa, ex->dev, &doff);
                int same_dev = (bs && bd && bs->dev == ex->dev && bd->dev == ex->dev);
                uint64_t s_span = (uint64_t)(h - 1U) * sp + w;
                uint64_t d_span = (uint64_t)(h - 1U) * dp + w;
                int no_ovf = (sVa <= UINT64_MAX - s_span && dVa <= UINT64_MAX - d_span);
                int safe_non_overlap = no_ovf && (dVa + d_span <= sVa || sVa + s_span <= dVa || (dVa == sVa && dp == sp));
                if (same_dev && w <= sp && w <= dp && safe_non_overlap) {
                    if (dVa == sVa && dp == sp) {
                        ex->aux[i].orig_kind = 14;
                        ex->aux[i].kind = 6; /* Safe no-op self-copy */
                    } else {
                        GCL6_LAUNCH_EX *nx = &ex->nodes[i];
                        uint64_t bits = sVa | dVa | (uint64_t)sp | (uint64_t)dp | (uint64_t)w;
                        uint64_t epr = ((bits & 15ULL) == 0ULL) ? (w >> 4) : (((bits & 3ULL) == 0ULL) ? (w >> 2) : w);
                        uint64_t tot = epr * (uint64_t)h;
                        uint32_t blocks = (uint32_t)((tot + 255ULL) / 256ULL);
                        if (blocks > 4096U) blocks = 4096U;
                        if (!blocks) blocks = 1U;
                        memset(nx, 0, sizeof(*nx));
                        nx->magic = GCL6_MAGIC;
                        nx->grid[0] = blocks; nx->grid[1] = 1U; nx->grid[2] = 1U;
                        nx->block[0] = 256U; nx->block[1] = 1U; nx->block[2] = 1U;
                        nx->prog_id = 0xFFFEU;
                        nx->param_bytes = 32U;
                        memcpy(nx->params + 0, &sVa, 8);
                        memcpy(nx->params + 8, &dVa, 8);
                        memcpy(nx->params + 16, &sp, 4);
                        memcpy(nx->params + 20, &dp, 4);
                        memcpy(nx->params + 24, &w, 4);
                        memcpy(nx->params + 28, &h, 4);
                        ex->aux[i].orig_kind = 14;
                        ex->aux[i].kind = 0;
                    }
                }
            }
        }
        uint32_t off = 0;
        while (off < ex->count) {
            if (ex->aux[off].kind != 0) {
                if (getenv("GCL6_GRAPH_PROF")) {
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
                if (!getenv("GCL6_NO_DAG")) {
                    uint32_t smask = 0U, nst = 0U;
                    for (uint32_t k = 0; k < run; k++) {
                        uint8_t s = ex->node_stream[off + k] & 31U;
                        if (!(smask & (1U << s))) { smask |= (1U << s); nst++; }
                    }
                    if (nst >= 2U) {
                        uint32_t ws = 0U, waves = 0U, heads = 0U, joins = 0U;
                        for (uint32_t k = 0; k <= run; k++) {
                            int split = (k == run);
                            if (!split && k > ws) {
                                int32_t xd = ex->node_max_xdep[off + k];
                                int32_t xd_rel = (xd >= (int32_t)off) ? (xd - (int32_t)off) : -1;
                                if (xd_rel >= (int32_t)ws) split = 1;
                                /* Keep at most 8 concurrent streams per wave (8 sem slots per bank) */
                                if (!split) {
                                    uint32_t wmask = 0U, wn = 0U;
                                    for (uint32_t j = ws; j <= k; j++) {
                                        uint8_t sj = ex->node_stream[off + j] & 31U;
                                        if (!(wmask & (1U << sj))) { wmask |= (1U << sj); wn++; }
                                    }
                                    if (wn > 8U) split = 1;
                                }
                                /* Ensure final node (TailQmd) is alone in its wave if prior wave had multiple streams */
                                if (!split && k + 1U == run) {
                                    uint8_t s_last = ex->node_stream[off + k] & 31U;
                                    for (uint32_t j = ws; j < k; j++) {
                                        if ((ex->node_stream[off + j] & 31U) != s_last) { split = 1; break; }
                                    }
                                }
                            }
                            if (split && k > ws) {
                                uint32_t we = k - 1U;
                                int is_last = (k == run);
                                uint32_t bankBase = (waves & 1U) ? 8U : 0U;
                                int32_t prev_on_s[32];
                                uint32_t nb = 0U;
                                for (int s = 0; s < 32; s++) prev_on_s[s] = -1;
                                for (uint32_t j = ws; j <= we; j++) {
                                    uint8_t sj = ex->node_stream[off + j] & 31U;
                                    uint64_t desc = GCL6_DAG_FLAG_VALID | GCL6_DAG_NEXT_NONE;
                                    if (prev_on_s[sj] < 0) {
                                        desc |= GCL6_DAG_FLAG_HEAD;
                                        heads++;
                                    } else {
                                        uint32_t p = (uint32_t)prev_on_s[sj];
                                        ex->nodes[off + p].rep[3] = (ex->nodes[off + p].rep[3] & ~GCL6_DAG_NEXT_MASK) | (uint64_t)j;
                                    }
                                    ex->nodes[off + j].rep[3] = desc;
                                    prev_on_s[sj] = (int32_t)j;
                                }
                                if (!is_last) {
                                    for (int s = 0; s < 32; s++) {
                                        if (prev_on_s[s] >= 0) {
                                            uint32_t t = (uint32_t)prev_on_s[s];
                                            uint64_t slot = (uint64_t)(bankBase + nb);
                                            ex->nodes[off + t].rep[3] |= GCL6_DAG_FLAG_TAIL_SEM | (slot << GCL6_DAG_SEM_SHIFT);
                                            nb++;
                                        }
                                    }
                                    ex->nodes[off + we].rep[3] |= GCL6_DAG_FLAG_WAVE_JOIN |
                                        ((waves & 1U) ? GCL6_DAG_BANK_BIT : 0ULL) |
                                        ((uint64_t)(nb & 0xFU) << GCL6_DAG_NBRANCH_SHIFT);
                                    joins += nb;
                                }
                                waves++;
                                ws = k;
                            }
                        }
                        if (getenv("GCL6_GRAPH_PROF")) {
                            fprintf(stderr, "[GCL-DAG] run=%u streams=%u waves=%u heads=%u joins=%u\n",
                                    run, nst, waves, heads, joins);
                            fflush(stderr);
                        }
                    }
                }
                uint64_t pq[8] = { GCL6_MAGIC, GCL6_OP_GRAPH_BUILD, (uint64_t)run, 0,0,0,0,0 };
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
                    ex->seg_len[off] = run;
                    for (uint32_t k = 0; k < run; k++) ex->node_seg_start[off + k] = off;
                } else {
                    DWORD gle = GetLastError();
                    dump_hang_diag(dc->h, "GBUILD");
                    if (getenv("GCL6_GRAPH_PROF")) {
                        fprintf(stderr, "[GCL-GBUILD-FAIL] off=%u run=%u pr2=%llu gle=%lu\n",
                                off, run, (unsigned long long)pr[2], (unsigned long)gle);
                        fflush(stderr);
                    }
                }
            }
            off += run;
        }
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
                drv_req(g_devs[g->dev].h, GCL6_OP_GRAPH_DESTROY, (uint64_t)g->seg_handle[i], 0, NULL, 0, NULL, NULL);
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
DLLEXPORT CUresult cuGraphLaunch(CUgraphExec hGraphExec, CUstream hStream) {
    (void)hStream;
    if (!hGraphExec) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraphExec;
    if (!g->count) return CUDA_SUCCESS;
    gcl_drv_dev *dc = &g_devs[g->dev];
    ensure_um_doorbell(g->dev);
    if (dc->d2d_q_cnt) flush_dev_d2d_q(g->dev);
    if (dc->w32_cnt) flush_dev_w32_why(g->dev, 7);
    if (dc->nbatch) flush_dev_batch(g->dev);
    {
        uint64_t cur_st = (uint64_t)(uintptr_t)hStream;
        int cur_nb = gcl_stream_is_nb_raw(hStream);
        if (!dc->hw_pending && dc->nbatch == 0U) dc->gr_all_nonblocking = cur_nb;
        else dc->gr_all_nonblocking = (dc->gr_all_nonblocking && cur_nb);
        if (dc->last_gr_stream != 0ULL && cur_st != dc->last_gr_stream) dc->gr_multi_stream = 1;
        dc->last_gr_stream = cur_st;
    }
    DWORD ret = 0;
    uint32_t gcap = GCL_MAX_BATCH;
    { const char *ev = getenv("GCL6_GRAPH_CAP"); if (ev && atoi(ev) > 0) gcap = (uint32_t)atoi(ev); }
    int gprof = getenv("GCL6_GRAPH_PROF") ? 1 : 0;
    ULONGLONG gp_t0 = gprof ? GetTickCount64() : 0;
    uint32_t gp_seg = 0, gp_aux = 0, gp_k1 = 0, gp_kb = 0;
    uint32_t off = 0;
    while (off < g->count) {
        if (g->aux[off].kind != 0) {
            gp_aux++;
            const gcl_graph_aux *a = &g->aux[off++];
            CUresult ar = CUDA_SUCCESS;
            if (a->kind == 1)      ar = cuMemcpyDtoD_v2((CUdeviceptr)a->dst, (CUdeviceptr)a->src, a->len);
            else if (a->kind == 2) ar = cuMemcpyDtoH_v2((void *)(uintptr_t)a->dst, (CUdeviceptr)a->src, a->len);
            else if (a->kind == 3) ar = cuMemcpyHtoD_v2((CUdeviceptr)a->dst, (const void *)(uintptr_t)a->src, a->len);
            else if (a->kind == 4) {
                if (a->h > 1U && a->sp > a->w) {
                    for (uint32_t y = 0; y < a->h; y++) {
                        ar = cuMemsetD8_v2((CUdeviceptr)(a->dst + (uint64_t)y * a->sp), a->uc, a->w);
                        if (ar != CUDA_SUCCESS) break;
                    }
                } else {
                    ar = cuMemsetD8_v2((CUdeviceptr)a->dst, a->uc, a->len);
                }
            }
            else if (a->kind == 5) {
                sync_dev_hw(g->dev);
                if (a->dst) {
                    if (a->uc == 1) ((void (*)(CUstream, CUresult, void *))(uintptr_t)a->dst)(hStream, CUDA_SUCCESS, (void *)(uintptr_t)a->src);
                    else ((void (*)(void *))(uintptr_t)a->dst)((void *)(uintptr_t)a->src);
                }
            }
            else if (a->kind == 6) { /* EMPTY */ }
            else if (a->kind == 7) {
                if (a->h > 1U && a->sp > a->w * 2U) {
                    for (uint32_t y = 0; y < a->h; y++) {
                        ar = cuMemsetD16_v2((CUdeviceptr)(a->dst + (uint64_t)y * a->sp), (unsigned short)a->val32, a->w);
                        if (ar != CUDA_SUCCESS) break;
                    }
                } else {
                    ar = cuMemsetD16_v2((CUdeviceptr)a->dst, (unsigned short)a->val32, a->len);
                }
            }
            else if (a->kind == 8) {
                if (a->h > 1U && a->sp > a->w * 4U) {
                    for (uint32_t y = 0; y < a->h; y++) {
                        ar = cuMemsetD32_v2((CUdeviceptr)(a->dst + (uint64_t)y * a->sp), a->val32, a->w);
                        if (ar != CUDA_SUCCESS) break;
                    }
                } else {
                    ar = cuMemsetD32_v2((CUdeviceptr)a->dst, a->val32, a->len);
                }
            }
            else if (a->kind == 9) ar = cuEventRecord((CUevent)(uintptr_t)a->dst, hStream);
            else if (a->kind == 10) ar = cuStreamWaitEvent(hStream, (CUevent)(uintptr_t)a->dst, 0);
            else if (a->kind == 11 && a->dst) {
                CUgraphExec childExec = NULL;
                ar = cuGraphInstantiate(&childExec, (CUgraph)(uintptr_t)a->dst, 0);
                if (ar == CUDA_SUCCESS && childExec) {
                    ar = cuGraphLaunch(childExec, hStream);
                    cuGraphExecDestroy(childExec);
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
                uint64_t uq[8] = { GCL6_MAGIC, GCL6_OP_GRAPH_UPDATE, (uint64_t)g->seg_handle[off], (uint64_t)g->seg_len[off], 0,0,0,0 };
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
                    drv_req(dc->h, GCL6_OP_GRAPH_DESTROY, (uint64_t)old_h, 0, NULL, 0, NULL, NULL);
                    g->seg_handle[off] = 0U;
                    uint64_t bq[8] = { GCL6_MAGIC, GCL6_OP_GRAPH_BUILD, (uint64_t)run, 0,0,0,0,0 };
                    uint64_t br[8] = { 0 };
                    GCL6_REQ_PKT bpkt = { 0 };
                    DWORD bret = 0;
                    bpkt.hdr_ptr = (uint64_t)(uintptr_t)bq; bpkt.hdr_bytes = sizeof(bq);
                    bpkt.rep_ptr = (uint64_t)(uintptr_t)br; bpkt.rep_bytes = sizeof(br);
                    bpkt.put_ptr = (uint64_t)(uintptr_t)&g->nodes[off];
                    bpkt.put_bytes = (uint32_t)((size_t)run * sizeof(GCL6_LAUNCH_EX));
                    if (gcl_ioctl(dc->h, IOCTL_GCL6_REQ, &bpkt, sizeof(bpkt), &bpkt, sizeof(bpkt), &bret, NULL) && br[2] != 0) {
                        g->seg_handle[off] = (uint32_t)br[2];
                        g->seg_dirty[off] = 0;
                        if (getenv("GCL6_GRAPH_PROF")) {
                            fprintf(stderr, "[nvcuda] graphUpdate fallback rebuild ok old_h=%u new_h=%u off=%u len=%u (gle=%lu)\n",
                                    old_h, g->seg_handle[off], off, run, (unsigned long)gle);
                            fflush(stderr);
                        }
                    } else {
                        DWORD bgle = GetLastError();
                        fprintf(stderr, "[nvcuda] graphUpdate fail h=%u off=%u len=%u ur2=%llu gle=%lu rebuild_br2=%llu bgle=%lu\n",
                                old_h, off, run, (unsigned long long)ur[2], (unsigned long)gle,
                                (unsigned long long)br[2], (unsigned long)bgle);
                        fflush(stderr);
                        g->seg_len[off] = 0U;
                        g->seg_dirty[off] = 0U;
                        for (uint32_t k = 0; k < run && off + k < g->count; k++) g->node_seg_start[off + k] = 0xFFFFFFFFU;
                        if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                        return CUDA_ERROR_UNKNOWN;
                    }
                } else {
                    g->seg_dirty[off] = 0;
                }
            }
            uint32_t prev_seg_handle = dc->last_seg_handle;
            {
                const char *n0 = g->node_fn[off] ? g->node_fn[off]->name :
                    (g->nodes[off].prog_id == 0xFFFEU ? "copy2d" : (g->nodes[off].prog_id == 0xFFFFU ? "copy" : "?"));
                const char *n1 = g->node_fn[off + 1] ? g->node_fn[off + 1]->name :
                    (g->nodes[off + 1].prog_id == 0xFFFEU ? "copy2d" : (g->nodes[off + 1].prog_id == 0xFFFFU ? "copy" : "?"));
                dc->last_seg_handle = g->seg_handle[off];
                dc->last_seg_count = g->seg_len[off];
                snprintf(dc->last_seg_n0, sizeof(dc->last_seg_n0), "%s", n0);
                snprintf(dc->last_seg_n1, sizeof(dc->last_seg_n1), "%s", n1);
                static int g_log_kern = -1;
                if (g_log_kern < 0) { const char *ev = getenv("GCL6_LOG_KERN"); g_log_kern = (ev && ev[0] && ev[0] != '0') ? 1 : 0; }
                if (g_log_kern) {
                    fprintf(stderr, "[kern] gexec h=%u prev_h=%u off=%u/%u cnt=%u n0='%s' n1='%s'\n",
                            dc->last_seg_handle, prev_seg_handle, off, g->count, dc->last_seg_count, dc->last_seg_n0, dc->last_seg_n1);
                    fflush(stderr);
                }
                watch_va_init();
                if (g_watch_va) {
                    for (uint32_t di = off; di < off + g->seg_len[off] && di < g->count; di++) {
                        if (g->node_fn[di]) watch_va_kern("G", g->node_fn[di]->name, &g->nodes[di]);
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
                                    fflush(stderr);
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
                            fflush(stderr);
                        }
                    }
                }
                {
                    const char *dk = getenv("GCL6_DUMP_KERN");
                    if (dk && dk[0]) {
                        for (uint32_t di = off; di < off + g->seg_len[off] && di < g->count; di++) {
                            if (g->node_fn[di] && strstr(g->node_fn[di]->name, dk)) {
                                GCL6_LAUNCH_EX *nx = &g->nodes[di];
                                fprintf(stderr, "[GDUMP] h=%u idx=%u %s pb=%u lmem=%u sh=%u g=(%u,%u,%u) b=(%u,%u,%u) regs=0x%x\n",
                                        dc->last_seg_handle, di, g->node_fn[di]->name, nx->param_bytes, nx->lmem_bytes, nx->shared_bytes,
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
                                fflush(stderr);
                            }
                        }
                    }
                }
            }
            if (wf_on()) {
                for (uint32_t wi = 0; wi < g->count; wi++) {
                    if (g->node_fn[wi] && strstr(g->node_fn[wi]->name, "wait_flag_ge")) {
                        uint64_t fv = 0; uint32_t fw = 0;
                        if (g->nodes[wi].param_bytes >= 12) {
                            memcpy(&fv, g->nodes[wi].params + 0, 8);
                            memcpy(&fw, g->nodes[wi].params + 8, 4);
                        }
                        g_wf_flag = fv; g_wf_want = fw;
                        void *fp = fv ? find_uva_host_ptr((CUdeviceptr)fv) : NULL;
                        fprintf(stderr, "[WF-GL] h=%u idx=%u flag=%llx want=%u hp=%p cur=%u\n",
                                g->seg_handle[off], wi, (unsigned long long)fv, fw, fp, fp ? *(volatile uint32_t *)fp : 0xDEADU);
                        fflush(stderr);
                    }
                }
            }
            uint64_t pq[8] = { GCL6_MAGIC, GCL6_OP_GRAPH_EXEC, (uint64_t)g->seg_handle[off], 0,0,0,0,0 };
            uint64_t pr[8] = { 0 };
            GCL6_REQ_PKT pkt = { 0 };
            DWORD pret = 0;
            pkt.hdr_ptr = (uint64_t)(uintptr_t)pq;
            pkt.hdr_bytes = sizeof(pq);
            pkt.rep_ptr = (uint64_t)(uintptr_t)pr;
            pkt.rep_bytes = sizeof(pr);
            if (!gcl_ioctl(dc->h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &pret, NULL)) {
                DWORD gle = GetLastError();
                dump_hang_diag(dc->h, "GEXEC");
                fprintf(stderr, "[nvcuda] graphExec fail h=%u prev_h=%u off=%u/%u gle=%lu\n",
                        g->seg_handle[off], prev_seg_handle, off, g->count, (unsigned long)gle);
                fflush(stderr);
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                return CUDA_ERROR_UNKNOWN;
            }
            dc->hw_pending = 1;
            dc->pending_tag = (uint32_t)pr[3];
            if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
            gp_seg++;
            off += g->seg_len[off];
            continue;
        }
        uint32_t chunk = 0;
        while (off + chunk < g->count && chunk < gcap && g->aux[off + chunk].kind == 0) chunk++;
        snprintf(dc->last_kern, sizeof(dc->last_kern), "%s", g->node_fn[off] ? g->node_fn[off]->name : "?");
        int use_dev_cs = dc->dev_cs_init;
        if (use_dev_cs) EnterCriticalSection(&dc->dev_cs); else if (g_cs_init) EnterCriticalSection(&g_um_cs);
        if (chunk == 1) {
            gp_k1++;
            if (!gcl_ioctl(dc->h, IOCTL_GCL6_LAUNCH_FAST,
                                 &g->nodes[off], sizeof(GCL6_LAUNCH_EX),
                                 NULL, 0, &ret, NULL)) {
                if (use_dev_cs) LeaveCriticalSection(&dc->dev_cs); else if (g_cs_init) LeaveCriticalSection(&g_um_cs);
                dump_hang_diag(dc->h, "FAST");
                fprintf(stderr, "[nvcuda] graphLaunch FAST fail off=%u/%u pid=%u name=%s g=%u,%u,%u b=%u,%u,%u regs=%u lmem=%u sh=%u pb=%u gle=%lu\n",
                        off, g->count, g->nodes[off].prog_id, g->node_fn[off] ? g->node_fn[off]->name : "?",
                        g->nodes[off].grid[0], g->nodes[off].grid[1], g->nodes[off].grid[2],
                        g->nodes[off].block[0], g->nodes[off].block[1], g->nodes[off].block[2],
                        g->nodes[off].regs, g->nodes[off].lmem_bytes, g->nodes[off].shared_bytes, g->nodes[off].param_bytes,
                        (unsigned long)GetLastError());
                if (getenv("GCL6_INK_WATCH")) {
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
                                    k, g->node_fn[k] ? g->node_fn[k]->name : "?",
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
            b.pad = GCL6_LAUNCH_BATCH_SYNC;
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
                            off + di, nx->prog_id, g->node_fn[off + di] ? g->node_fn[off + di]->name : "?",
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
    (void)mode;
    if (g_capturing) return (CUresult)900 /* CUDA_ERROR_STREAM_CAPTURE_UNSUPPORTED */;
    g_capturing = 1;
    g_cap_ev_rec = 0; g_cap_ev_wait = 0; g_cap_nstreams = 0;
    for (int i = 0; i < 32; ++i) { g_cap_stream_last[i] = -1; g_cap_stream_xdep[i] = -1; }
    gcl_cap_track_stream(hStream);
    if (g_cap_graph && g_cap_owns_graph) {
        if (g_cap_graph->meta && InterlockedDecrement(&g_cap_graph->meta->refcnt) == 0) free(g_cap_graph->meta);
        gcl_graph_free_aux_owned(g_cap_graph);
        free(g_cap_graph);
    }
    g_cap_owns_graph = 0;
    g_cap_graph = (gcl_graph *)calloc(1, sizeof(gcl_graph));
    if (!g_cap_graph) { g_capturing = 0; return CUDA_ERROR_OUT_OF_MEMORY; }
    g_cap_graph->meta = (gcl_graph_meta *)calloc(1, sizeof(*g_cap_graph->meta));
    if (!g_cap_graph->meta) { free(g_cap_graph); g_cap_graph = NULL; g_capturing = 0; return CUDA_ERROR_OUT_OF_MEMORY; }
    g_cap_graph->meta->refcnt = 1;
    g_cap_owns_graph = 1;
    memset(g_cap_graph->node_seg_start, 0xFF, sizeof(g_cap_graph->node_seg_start));
    g_cap_graph->dev = g_cur_dev;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamBeginCapture(CUstream hStream, int mode) { return cuStreamBeginCapture_v2(hStream, mode); }
DLLEXPORT CUresult cuStreamEndCapture(CUstream hStream, CUgraph *phGraph) {
    (void)hStream;
    if (!phGraph || !g_capturing || !g_cap_graph) return CUDA_ERROR_INVALID_VALUE;
    if (getenv("GCL6_GRAPH_PROF") && g_cap_graph->count >= 16) {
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
                const char *nm = g_cap_graph->node_fn[i] ? g_cap_graph->node_fn[i]->name : "?";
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
    (void)hStream;
    if (captureStatus) *captureStatus = g_capturing ? 1 : 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamWaitEvent(CUstream hStream, CUevent hEvent, unsigned int Flags) {
    (void)Flags;
    if (g_capturing) {
        uint8_t si = gcl_cap_track_stream(hStream);
        int32_t evn = hEvent ? (((gcl_drv_event *)hEvent)->cap_node_plus1 - 1) : -1;
        if (evn >= 0 && evn > g_cap_stream_xdep[si]) g_cap_stream_xdep[si] = evn;
        g_cap_ev_wait++;
        return CUDA_SUCCESS;
    }
    if (hEvent && g_ndevs > 0) {
        const gcl_drv_event *ev = (const gcl_drv_event *)hEvent;
        int ev_dev = ev->dev;
        if (ev_dev >= 0 && ev_dev < g_ndevs) {
            /* Cross-device or cross-stream event wait must flush & sync prior GR0/CE2 work */
            if (ev_dev != g_cur_dev || ev->stream != (uint64_t)(uintptr_t)hStream) {
                if (g_devs[ev_dev].nbatch) {
                    CUresult fr = flush_dev_batch(ev_dev);
                    if (fr != CUDA_SUCCESS) return fr;
                }
                if (g_devs[ev_dev].hw_pending) {
                    CUresult sr = sync_dev_hw(ev_dev);
                    if (sr != CUDA_SUCCESS) return sr;
                }
            }
        }
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamAttachMemAsync(CUstream hStream, CUdeviceptr dptr, size_t length, unsigned int flags) {
    (void)hStream; (void)dptr; (void)length; (void)flags;
    return CUDA_SUCCESS;
}

DLLEXPORT CUresult cuCtxResetPersistingL2Cache(void) { return CUDA_SUCCESS; }
DLLEXPORT CUresult cuStreamGetFlags(CUstream hStream, unsigned int *flags) {
    if (flags) *flags = gcl_is_stream(hStream) ? ((const gcl_drv_stream *)hStream)->flags : 0U;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamGetPriority(CUstream hStream, int *priority) {
    if (priority) *priority = gcl_is_stream(hStream) ? ((const gcl_drv_stream *)hStream)->priority : 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamGetCtx(CUstream hStream, CUcontext *pctx) {
    if (gcl_is_stream(hStream)) {
        int d = ((const gcl_drv_stream *)hStream)->dev;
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
    if (streamId) *streamId = gcl_is_stream(hStream) ? ((const gcl_drv_stream *)hStream)->id : (unsigned long long)(uintptr_t)hStream;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamGetAttribute(CUstream hStream, int attr, void *value_out) {
    (void)hStream;
    if (!value_out || !g_ndevs) return CUDA_ERROR_INVALID_VALUE;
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
    (void)hStream;
    if (!value || !g_ndevs) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_dev *dc = &g_devs[g_cur_dev];
    if (attr == 1 /* CU_STREAM_ATTRIBUTE_ACCESS_POLICY_WINDOW */) {
        memcpy(dc->stream_attr_apw, value, 32);
    } else if (attr == 3 /* CU_STREAM_ATTRIBUTE_SYNCHRONIZATION_POLICY */) {
        dc->stream_sync_policy = *(const int *)value;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamCopyAttributes(CUstream dst, CUstream src) {
    (void)dst; (void)src;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemPoolSetAccess(CUmemoryPool pool, const void *map, size_t count) {
    (void)pool; (void)map; (void)count;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemPoolGetAccess(int *flags, CUmemoryPool memPool, void *location) {
    (void)memPool; (void)location;
    if (flags) *flags = 2; /* CU_MEM_ACCESS_FLAGS_PROT_READWRITE */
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

#define GCL_MAX_GLOB_CACHE 4096
typedef struct {
    gcl_drv_mod *mod;
    int dev;
    char name[256];
    CUdeviceptr va;
    size_t sz;
} gcl_drv_glob;
static gcl_drv_glob g_glob_cache[GCL_MAX_GLOB_CACHE];
static int g_glob_cache_n = 0;

DLLEXPORT CUresult cuModuleGetGlobal_v2(CUdeviceptr *dptr, size_t *bytes, CUmodule hmod, const char *name) {
    if (!hmod || !name) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_mod *m = (gcl_drv_mod *)hmod;
    if (!m->cubin && m->comp_buf) mod_ensure_cubin(m);
    if (!m->cubin || m->cubin_len < sizeof(Elf64_Ehdr)) return CUDA_ERROR_NOT_FOUND;

    if (!m->sym_checked) {
        m->sym_checked = 1;
        const uint8_t *b0 = m->cubin;
        const Elf64_Ehdr *eh0 = (const Elf64_Ehdr *)b0;
        const Elf64_Shdr *sh0 = (const Elf64_Shdr *)(b0 + eh0->e_shoff);
        uint32_t sc = 0;
        for (int s = 0; s < eh0->e_shnum; s++) {
            if (sh0[s].sh_type != 2 /* SHT_SYMTAB */ || sh0[s].sh_entsize < sizeof(Elf64_Sym)) continue;
            if (sh0[s].sh_link >= eh0->e_shnum) continue;
            const char *strtab = (const char *)(b0 + sh0[sh0[s].sh_link].sh_offset);
            size_t nsyms = (size_t)(sh0[s].sh_size / sh0[s].sh_entsize);
            const uint8_t *symbase = b0 + sh0[s].sh_offset;
            for (size_t k = 0; k < nsyms; k++) {
                const Elf64_Sym *sym = (const Elf64_Sym *)(symbase + k * sh0[s].sh_entsize);
                const char *sname = strtab + sym->st_name;
                if (sname[0]) {
                    gcl_bloom_add(m->sym_bloom, fnv1a64(sname));
                    sc++;
                }
            }
        }
        m->has_syms = sc ? 1U : 0U;
    }
    if (!m->has_syms || !gcl_bloom_may_have(m->sym_bloom, fnv1a64(name))) {
        if (dptr) *dptr = 0;
        if (bytes) *bytes = 0;
        return CUDA_ERROR_NOT_FOUND;
    }

    for (int i = 0; i < g_glob_cache_n; i++) {
        if (g_glob_cache[i].mod == m && g_glob_cache[i].dev == g_cur_dev &&
            strcmp(g_glob_cache[i].name, name) == 0) {
            if (dptr) *dptr = g_glob_cache[i].va;
            if (bytes) *bytes = g_glob_cache[i].sz;
            return CUDA_SUCCESS;
        }
    }

    const uint8_t *b = m->cubin;
    const Elf64_Ehdr *eh = (const Elf64_Ehdr *)b;
    const Elf64_Shdr *sh = (const Elf64_Shdr *)(b + eh->e_shoff);
    for (int s = 0; s < eh->e_shnum; s++) {
        if (sh[s].sh_type != 2 /* SHT_SYMTAB */ || sh[s].sh_entsize < sizeof(Elf64_Sym)) continue;
        if (sh[s].sh_link >= eh->e_shnum) continue;
        const char *strtab = (const char *)(b + sh[sh[s].sh_link].sh_offset);
        size_t nsyms = (size_t)(sh[s].sh_size / sh[s].sh_entsize);
        const uint8_t *symbase = b + sh[s].sh_offset;
        for (size_t k = 0; k < nsyms; k++) {
            const Elf64_Sym *sym = (const Elf64_Sym *)(symbase + k * sh[s].sh_entsize);
            const char *sname = strtab + sym->st_name;
            if (strcmp(sname, name) == 0) {
                size_t sz = (size_t)(sym->st_size ? sym->st_size : 16);
                CUdeviceptr va = 0;
                CUresult r = cuMemAlloc_v2(&va, sz);
                if (r != CUDA_SUCCESS) return r;
                if (sym->st_shndx < eh->e_shnum && sh[sym->st_shndx].sh_type != 8 /* SHT_NOBITS */ &&
                    sym->st_value + sym->st_size <= sh[sym->st_shndx].sh_size && sym->st_size > 0) {
                    const uint8_t *init = b + sh[sym->st_shndx].sh_offset + sym->st_value;
                    cuMemcpyHtoD_v2(va, init, (size_t)sym->st_size);
                }
                if (g_glob_cache_n < GCL_MAX_GLOB_CACHE) {
                    gcl_drv_glob *g = &g_glob_cache[g_glob_cache_n++];
                    g->mod = m;
                    g->dev = g_cur_dev;
                    snprintf(g->name, sizeof(g->name), "%s", name);
                    g->va = va;
                    g->sz = sz;
                }
                if (dptr) *dptr = va;
                if (bytes) *bytes = sz;
                NLOG("[nvcuda] cuModuleGetGlobal(%s) -> va=0x%llx sz=%zu\n",
                     name, (unsigned long long)va, sz);
                if (strstr(name, "deviceConstants")) g_after_glob = 1;
                return CUDA_SUCCESS;
            }
        }
    }
    NLOG("[nvcuda] cuModuleGetGlobal(%s) NOT_FOUND\n", name);
    if (dptr) *dptr = 0;
    if (bytes) *bytes = 0;
    return CUDA_ERROR_NOT_FOUND;
}
DLLEXPORT CUresult cuFuncGetName(const char **name, CUfunction hfunc) {
    if (!name || !hfunc) return CUDA_ERROR_INVALID_VALUE;
    *name = ((gcl_drv_func *)hfunc)->name;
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
    gcl_drv_stream *s = (gcl_drv_stream *)calloc(1, sizeof(*s));
    if (!s) return CUDA_ERROR_OUT_OF_MEMORY;
    s->magic = GCL_STREAM_MAGIC;
    s->flags = flags;
    s->priority = priority;
    s->dev = g_cur_dev;
    s->id = (unsigned long long)InterlockedIncrement64(&g_next_stream_id);
    *phStream = (CUstream)s;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamGetDevice(CUstream hStream, CUdevice *device) {
    if (gcl_is_stream(hStream) && device) {
        *device = ((const gcl_drv_stream *)hStream)->dev;
        return CUDA_SUCCESS;
    }
    return cuCtxGetDevice(device);
}
DLLEXPORT CUresult cuEventRecordWithFlags(CUevent hEvent, CUstream hStream, unsigned int flags) {
    (void)flags;
    return cuEventRecord(hEvent, hStream);
}
DLLEXPORT CUresult cuThreadExchangeStreamCaptureMode(int *mode) {
    if (mode) *mode = 0; /* CU_STREAM_CAPTURE_MODE_GLOBAL */
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamGetCaptureInfo(CUstream hStream, int *captureStatus, unsigned long long *id) {
    (void)hStream;
    if (captureStatus) *captureStatus = g_capturing ? 1 : 0;
    if (id) *id = 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamGetCaptureInfo_v2(CUstream hStream, int *captureStatus, unsigned long long *id, CUgraph *graph, const CUgraphNode **deps, size_t *numDeps) {
    (void)hStream;
    if (captureStatus) *captureStatus = g_capturing ? 1 : 0;
    if (id) *id = g_capturing ? 1ULL : 0ULL;
    if (graph) *graph = g_cap_graph;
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
    } *c = config;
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
        gcl_drv_func *fn = (gcl_drv_func *)func;
        dev = fn->dev;
        if (fn->regs > 0) regs = fn->regs;
        static_smem = fn->shmem;
    }
    if (dev >= 0 && dev < g_ndevs) {
        if (g_devs[dev].max_threads_per_sm > 0) max_thr = g_devs[dev].max_threads_per_sm;
        if (g_devs[dev].max_blocks_per_sm > 0)  max_blk = g_devs[dev].max_blocks_per_sm;
        if (g_devs[dev].max_smem_per_sm > 0)    max_smem = g_devs[dev].max_smem_per_sm;
    }
    int by_thr = max_thr / blockSize;
    if (by_thr > max_blk) by_thr = max_blk;
    uint32_t regs_per_cta = ((regs + 7U) & ~7U) * (uint32_t)((blockSize + 31) & ~31);
    int by_reg = regs_per_cta ? (int)(65536U / regs_per_cta) : max_blk;
    size_t tot_smem = ((size_t)static_smem + dynamicSMemSize + 255ULL) & ~255ULL;
    int by_smem = tot_smem ? (int)((size_t)max_smem / tot_smem) : max_blk;
    int res = by_thr;
    if (by_reg < res) res = by_reg;
    if (by_smem < res) res = by_smem;
    if (res < 0) res = 0;
    *numBlocks = res;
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
    (void)p;
    if (pFlags) *pFlags = 0;
    return CUDA_SUCCESS;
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
} gcl_link_state;

DLLEXPORT CUresult cuLinkCreate_v2(unsigned int numOptions, void *options, void **optionValues, void **stateOut) {
    (void)numOptions; (void)options; (void)optionValues;
    if (!stateOut) return CUDA_ERROR_INVALID_VALUE;
    gcl_link_state *ls = (gcl_link_state *)calloc(1, sizeof(*ls));
    if (!ls) return CUDA_ERROR_OUT_OF_MEMORY;
    *stateOut = ls;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuLinkCreate(unsigned int numOptions, void *options, void **optionValues, void **stateOut) {
    return cuLinkCreate_v2(numOptions, options, optionValues, stateOut);
}
DLLEXPORT CUresult cuLinkAddData_v2(void *state, int type, void *data, size_t size, const char *name, unsigned int numOptions, void *options, void **optionValues) {
    (void)type; (void)name; (void)numOptions; (void)options; (void)optionValues;
    gcl_link_state *ls = (gcl_link_state *)state;
    if (!ls || !data || !size) return CUDA_SUCCESS;
    /* Keep the largest/latest cubin ELF (0x7f ELF) or raw payload */
    if (!ls->buf || (size >= 4 && ((const uint8_t *)data)[0] == 0x7f && ((const uint8_t *)data)[1] == 'E')) {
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
    gcl_drv_func *fn = (gcl_drv_func *)kernel;
    *pLib = (CUmodule)fn->mod;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuDevicePrimaryCtxRelease_v2(CUdevice dev) { return cuDevicePrimaryCtxRelease(dev); }
DLLEXPORT CUresult cuDevicePrimaryCtxReset_v2(CUdevice dev) { return cuDevicePrimaryCtxReset(dev); }
DLLEXPORT CUresult cuDevicePrimaryCtxSetFlags_v2(CUdevice dev, unsigned int flags) { return cuDevicePrimaryCtxSetFlags(dev, flags); }
DLLEXPORT CUresult cuCtxCreate_v4(CUcontext *pctx, void *ctxCreateParams, unsigned int flags, CUdevice dev) {
    (void)ctxCreateParams;
    return cuCtxCreate_v2(pctx, flags, dev);
}
DLLEXPORT CUresult cuMemsetD16_v2(CUdeviceptr dstDevice, unsigned short us, size_t N) {
    if (!N) return CUDA_SUCCESS;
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
DLLEXPORT CUresult cuMemsetD16Async(CUdeviceptr d, unsigned short us, size_t N, CUstream st) {
    if (g_capturing) { gcl_capture_push_aux32(7, (uint32_t)us, (uint64_t)d, 0, N, g_cur_dev, st); return CUDA_SUCCESS; }
    return cuMemsetD16_v2(d, us, N);
}
DLLEXPORT CUresult cuMemsetD32_v2(CUdeviceptr dstDevice, unsigned int ui, size_t N) {
    if (!N) return CUDA_SUCCESS;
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
DLLEXPORT CUresult cuMemsetD32Async(CUdeviceptr d, unsigned int ui, size_t N, CUstream st) {
    if (g_capturing) { gcl_capture_push_aux32(8, ui, (uint64_t)d, 0, N, g_cur_dev, st); return CUDA_SUCCESS; }
    return cuMemsetD32_v2(d, ui, N);
}
DLLEXPORT CUresult cuLaunchHostFunc(CUstream hStream, void (*fn)(void *), void *userData) {
    if (!fn) return CUDA_ERROR_INVALID_VALUE;
    if (g_capturing) {
        gcl_capture_push_aux(5, 0, (uint64_t)(uintptr_t)fn, (uint64_t)(uintptr_t)userData, 0, g_cur_dev, hStream);
        return CUDA_SUCCESS;
    }
    flush_all_batches();
    sync_dev_hw(g_cur_dev);
    fn(userData);
    return CUDA_SUCCESS;
}
static int check_wait_cond32(uint32_t cur, uint32_t val, unsigned int flags) {
    switch (flags & 0xFU) {
        case 0: return ((int32_t)(cur - val) >= 0); /* GEQ */
        case 1: return (cur == val);                /* EQ */
        case 2: return ((cur & val) != 0);          /* AND */
        case 3: return (~(cur | val) != 0);         /* NOR */
        default: return (cur == val);
    }
}
DLLEXPORT CUresult cuStreamWaitValue32(CUstream stream, CUdeviceptr addr, unsigned int value, unsigned int flags) {
    (void)stream;
    if (!addr) return CUDA_ERROR_INVALID_VALUE;
    CUresult r = flush_all_batches();
    if (r != CUDA_SUCCESS) return r;
    sync_dev_hw(g_cur_dev);
    void *hp = find_uva_host_ptr(addr);
    ULONGLONG t0 = GetTickCount64();
    for (;;) {
        uint32_t cur = 0;
        if (hp) {
            cur = *(volatile uint32_t *)hp;
        } else {
            CUresult dr = cuMemcpyDtoH_v2(&cur, addr, 4);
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
    (void)stream; (void)flags;
    if (!addr) return CUDA_ERROR_INVALID_VALUE;
    if (wf_on()) {
        fprintf(stderr, "[WF-WR32] st=%p addr=%llx val=%u\n", (void *)stream, (unsigned long long)addr, value);
        fflush(stderr);
    }
    flush_all_batches();
    sync_dev_hw(g_cur_dev);
    void *hp = find_uva_host_ptr(addr);
    if (hp) {
        *(volatile uint32_t *)hp = value;
        _mm_sfence();
        return CUDA_SUCCESS;
    }
    return cuMemcpyHtoD_v2(addr, &value, 4);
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
    (void)stream;
    if (!addr) return CUDA_ERROR_INVALID_VALUE;
    CUresult r = flush_all_batches();
    if (r != CUDA_SUCCESS) return r;
    sync_dev_hw(g_cur_dev);
    void *hp = find_uva_host_ptr(addr);
    ULONGLONG t0 = GetTickCount64();
    for (;;) {
        uint64_t cur = 0;
        if (hp) {
            cur = *(volatile uint64_t *)hp;
        } else {
            CUresult dr = cuMemcpyDtoH_v2(&cur, addr, 8);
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
    (void)stream; (void)flags;
    if (!addr) return CUDA_ERROR_INVALID_VALUE;
    flush_all_batches();
    sync_dev_hw(g_cur_dev);
    void *hp = find_uva_host_ptr(addr);
    if (hp) {
        *(volatile uint64_t *)hp = value;
        _mm_sfence();
        return CUDA_SUCCESS;
    }
    return cuMemcpyHtoD_v2(addr, &value, 8);
}
DLLEXPORT CUresult cuStreamWriteValue64_v2(CUstream stream, CUdeviceptr addr, uint64_t value, unsigned int flags) {
    return cuStreamWriteValue64(stream, addr, value, flags);
}
typedef void (*CUstreamCallback)(CUstream hStream, CUresult status, void *userData);
DLLEXPORT CUresult cuStreamAddCallback(CUstream hStream, CUstreamCallback callback, void *userData, unsigned int flags) {
    (void)flags;
    if (!callback) return CUDA_ERROR_INVALID_VALUE;
    if (g_capturing) {
        gcl_capture_push_aux(5, 1, (uint64_t)(uintptr_t)callback, (uint64_t)(uintptr_t)userData, 0, g_cur_dev, hStream);
        return CUDA_SUCCESS;
    }
    CUresult r = flush_all_batches();
    if (r != CUDA_SUCCESS) return r;
    sync_dev_hw(g_cur_dev);
    callback(hStream, CUDA_SUCCESS, userData);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamBatchMemOp(CUstream stream, unsigned int count, void *paramArray, unsigned int flags) {
    (void)flags;
    if (count && !paramArray) return CUDA_ERROR_INVALID_VALUE;
    const uint8_t *base = (const uint8_t *)paramArray;
    for (unsigned int i = 0; i < count; i++) {
        /* CUstreamBatchMemOpParams union size = 48 bytes */
        const uint8_t *e = base + (size_t)i * 48;
        uint32_t op = *(const uint32_t *)(e + 0);
        uint64_t addr = *(const uint64_t *)(e + 8);
        uint32_t val = *(const uint32_t *)(e + 16);
        uint64_t val64 = *(const uint64_t *)(e + 16);
        uint32_t op_flags = *(const uint32_t *)(e + 24);
        CUresult r = CUDA_SUCCESS;
        if (op == 1U) r = cuStreamWaitValue32(stream, (CUdeviceptr)addr, val, op_flags);
        else if (op == 2U) r = cuStreamWriteValue32(stream, (CUdeviceptr)addr, val, op_flags);
        else if (op == 4U) r = cuStreamWaitValue64(stream, (CUdeviceptr)addr, val64, op_flags);
        else if (op == 5U) r = cuStreamWriteValue64(stream, (CUdeviceptr)addr, val64, op_flags);
        else if (op == 3U || op == 6U) { flush_all_batches(); r = sync_dev_hw(g_cur_dev); }
        if (r != CUDA_SUCCESS) return r;
    }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamBatchMemOp_v2(CUstream stream, unsigned int count, void *paramArray, unsigned int flags) {
    return cuStreamBatchMemOp(stream, count, paramArray, flags);
}
DLLEXPORT CUresult cuGraphKernelNodeGetParams(CUgraphNode hNode, void *nodeParams) {
    if (!hNode || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    if (ref->magic != GCL_GNODE_MAGIC || !ref->graph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)ref->graph;
    uint32_t idx = ref->idx;
    if (idx >= g->count || g->aux[idx].kind != 0 || !g->node_fn[idx]) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_func *fn = g->node_fn[idx];
    memset(g->node_param_ptrs[idx], 0, sizeof(g->node_param_ptrs[idx]));
    for (int i = 0; i < fn->nparams; i++) {
        if (fn->kp[i].ord < 64) {
            g->node_param_ptrs[idx][fn->kp[i].ord] = g->nodes[idx].params + fn->kp[i].off;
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
    if (ref->magic != GCL_GNODE_MAGIC) return CUDA_ERROR_INVALID_VALUE;
    return gcl_apply_kernel_node_params((gcl_graph *)hGraphExec, ref->idx, nodeParams, 0);
}
DLLEXPORT CUresult cuGraphExecKernelNodeSetParams_v2(CUgraphExec hGraphExec, CUgraphNode hNode, const void *nodeParams) {
    if (!hGraphExec || !hNode || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    if (ref->magic != GCL_GNODE_MAGIC) return CUDA_ERROR_INVALID_VALUE;
    return gcl_apply_kernel_node_params((gcl_graph *)hGraphExec, ref->idx, nodeParams, 1);
}
DLLEXPORT CUresult cuGraphExecUpdate(CUgraphExec hGraphExec, CUgraph hGraph, CUgraphNode *hErrorNode_out, int *updateResult_out) {
    if (!hGraphExec || !hGraph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *ex = (gcl_graph *)hGraphExec;
    gcl_graph *src = (gcl_graph *)hGraph;
    if (ex->count != src->count) {
        if (updateResult_out) *updateResult_out = 2; /* TOPOLOGY_CHANGED */
        if (hErrorNode_out) *hErrorNode_out = NULL;
        return CUDA_SUCCESS;
    }
    for (uint32_t i = 0; i < ex->count; i++) {
        uint8_t ex_kind = ex->aux[i].orig_kind ? ex->aux[i].orig_kind : ex->aux[i].kind;
        if (ex_kind != src->aux[i].kind) {
            if (updateResult_out) *updateResult_out = 3; /* NODE_TYPE_CHANGED */
            if (hErrorNode_out) *hErrorNode_out = src->meta ? (CUgraphNode)&src->meta->refs[i] : NULL;
            return CUDA_SUCCESS;
        }
        if (ex->node_stream[i] != src->node_stream[i] || ex->node_max_xdep[i] != src->node_max_xdep[i]) {
            if (updateResult_out) *updateResult_out = 2; /* TOPOLOGY_CHANGED */
            if (hErrorNode_out) *hErrorNode_out = src->meta ? (CUgraphNode)&src->meta->refs[i] : NULL;
            return CUDA_SUCCESS;
        }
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
                gcl_exec_invalidate_seg(ex, i);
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
            uint64_t saved_dag = ex->nodes[i].rep[3];
            ex->nodes[i] = src->nodes[i];
            ex->nodes[i].rep[3] = saved_dag;
            ex->node_fn[i] = src->node_fn[i];
            ex->node_dyn_shmem[i] = src->node_dyn_shmem[i];
            if (ex->node_seg_start[i] != 0xFFFFFFFFU) ex->seg_dirty[ex->node_seg_start[i]] = 1;
        } else if (ex->node_seg_start[i] != 0xFFFFFFFFU) {
            gcl_exec_invalidate_seg(ex, i);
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
    else if (k == 1 || k == 2 || k == 3 || k == 14) *type = 1; /* MEMCPY */
    else if (k == 4 || k == 7 || k == 8) *type = 2; /* MEMSET */
    else if (k == 5) *type = 3;                /* HOST */
    else if (k == 6) *type = 5;                /* CU_GRAPH_NODE_TYPE_EMPTY */
    else if (k == 9) *type = 7;                /* CU_GRAPH_NODE_TYPE_EVENT_RECORD */
    else if (k == 10) *type = 6;               /* CU_GRAPH_NODE_TYPE_WAIT_EVENT */
    else if (k == 11) *type = 4;               /* CU_GRAPH_NODE_TYPE_GRAPH (child) */
    else if (k == 12) *type = 10;              /* CU_GRAPH_NODE_TYPE_MEM_ALLOC */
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
    size_t sp = c->srcPitch ? c->srcPitch : c->WidthInBytes;
    size_t dp = c->dstPitch ? c->dstPitch : c->WidthInBytes;
    int st = c->srcMemoryType;
    int dt = c->dstMemoryType;
    const void *s_raw_host = c->srcHost;
    void *d_raw_host = c->dstHost;
    if (st == 4) {
        if (find_buf_cur_first(c->srcDevice, &(uint64_t){0})) st = 2;
        else { st = 1; s_raw_host = (const void *)(uintptr_t)c->srcDevice; }
    }
    if (dt == 4) {
        if (find_buf_cur_first(c->dstDevice, &(uint64_t){0})) dt = 2;
        else { dt = 1; d_raw_host = (void *)(uintptr_t)c->dstDevice; }
    }
    const uint8_t *sh = (const uint8_t *)s_raw_host + c->srcY * sp + c->srcXInBytes;
    uint8_t *dh = (uint8_t *)d_raw_host + c->dstY * dp + c->dstXInBytes;
    CUdeviceptr sd = c->srcDevice + c->srcY * sp + c->srcXInBytes;
    CUdeviceptr dd = c->dstDevice + c->dstY * dp + c->dstXInBytes;
    if (dt == 2) {
        size_t d_span = (c->Height - 1U) * dp + c->WidthInBytes;
        watch_va_xfer("2D", (uint64_t)dd, (st == 1) ? sh : NULL, d_span);
        if (g_watch_va && (uint64_t)dd <= g_watch_va && (uint64_t)dd + d_span > g_watch_va) {
            fprintf(stderr, "[WVA 2DP] s=%llx d=%llx sp=%zu dp=%zu w=%zu h=%zu\n",
                    (unsigned long long)sd, (unsigned long long)dd, sp, dp, c->WidthInBytes, c->Height);
            fflush(stderr);
        }
    }
    if (sp == c->WidthInBytes && dp == c->WidthInBytes) {
        size_t tot = c->WidthInBytes * c->Height;
        if (st == 1 && dt == 2) return cuMemcpyHtoD_v2(dd, sh, tot);
        if (st == 2 && dt == 1) return cuMemcpyDtoH_v2(dh, sd, tot);
        if (st == 2 && dt == 2) return cuMemcpyDtoD_v2(dd, sd, tot);
        memcpy(dh, sh, tot);
        return CUDA_SUCCESS;
    }
    if (st == 2 && dt == 2) {
        size_t s_span = (c->Height - 1U) * sp + c->WidthInBytes;
        size_t d_span = (c->Height - 1U) * dp + c->WidthInBytes;
        int ovf = ((uint64_t)sd > UINT64_MAX - s_span) || ((uint64_t)dd > UINT64_MAX - d_span);
        int overlaps = ovf || ((uint64_t)dd < (uint64_t)sd + s_span && (uint64_t)sd < (uint64_t)dd + d_span);
        if (overlaps) {
            if (dd == sd && dp == sp) return CUDA_SUCCESS;
            if (!ovf && dd >= sd && dp >= sp) {
                for (size_t i = c->Height; i > 0; i--) {
                    size_t y = i - 1U;
                    CUresult r = cuMemcpyDtoD_v2(dd + y * dp, sd + y * sp, c->WidthInBytes);
                    if (r != CUDA_SUCCESS) return r;
                }
                return CUDA_SUCCESS;
            }
            if (!ovf && dd <= sd && dp <= sp) {
                for (size_t y = 0; y < c->Height; y++) {
                    CUresult r = cuMemcpyDtoD_v2(dd + y * dp, sd + y * sp, c->WidthInBytes);
                    if (r != CUDA_SUCCESS) return r;
                }
                return CUDA_SUCCESS;
            }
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
        if (!getenv("GCL6_NO_CE2D") &&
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
    if (g_capturing && pCopy) {
        if (!g_cap_graph || g_cap_graph->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
        const struct {
            size_t srcXInBytes, srcY; int srcMemoryType; const void *srcHost; CUdeviceptr srcDevice; void *srcArray; size_t srcPitch;
            size_t dstXInBytes, dstY; int dstMemoryType; void *dstHost; CUdeviceptr dstDevice; void *dstArray; size_t dstPitch;
            size_t WidthInBytes, Height;
        } *c = pCopy;
        if (!c->WidthInBytes || !c->Height) return CUDA_SUCCESS;
        size_t sp = c->srcPitch ? c->srcPitch : c->WidthInBytes;
        size_t dp = c->dstPitch ? c->dstPitch : c->WidthInBytes;
        int st = c->srcMemoryType, dt = c->dstMemoryType;
        const void *s_raw_host = c->srcHost;
        void *d_raw_host = c->dstHost;
        if (st == 4) {
            if (find_buf_cur_first(c->srcDevice, &(uint64_t){0})) st = 2;
            else { st = 1; s_raw_host = (const void *)(uintptr_t)c->srcDevice; }
        }
        if (dt == 4) {
            if (find_buf_cur_first(c->dstDevice, &(uint64_t){0})) dt = 2;
            else { dt = 1; d_raw_host = (void *)(uintptr_t)c->dstDevice; }
        }
        if ((st != 1 && st != 2) || (dt != 1 && dt != 2)) return CUDA_ERROR_NOT_SUPPORTED;
        uint64_t src = (st == 1) ? (uint64_t)(uintptr_t)((const uint8_t *)s_raw_host + c->srcY * sp + c->srcXInBytes)
                                 : (uint64_t)(c->srcDevice + c->srcY * sp + c->srcXInBytes);
        uint64_t dst = (dt == 1) ? (uint64_t)(uintptr_t)((uint8_t *)d_raw_host + c->dstY * dp + c->dstXInBytes)
                                 : (uint64_t)(c->dstDevice + c->dstY * dp + c->dstXInBytes);
        if (dt == 2) {
            size_t d_span = (c->Height - 1U) * dp + c->WidthInBytes;
            watch_va_xfer("2DA", dst, (st == 1) ? (const void *)(uintptr_t)src : NULL, d_span);
        }
        if (c->Height == 1 || (sp == c->WidthInBytes && dp == c->WidthInBytes)) {
            if (st == 1 && dt == 1) {
                memcpy((void *)(uintptr_t)dst, (const void *)(uintptr_t)src, c->WidthInBytes * c->Height);
                return CUDA_SUCCESS;
            }
            uint8_t kind = (st == 2 && dt == 2) ? 1 : ((st == 2 && dt == 1) ? 2 : 3);
            if (kind == 3) return gcl_capture_push_h2d_snapshot(dst, (const void *)(uintptr_t)src, c->WidthInBytes * c->Height, g_cur_dev, hStream);
            gcl_capture_push_aux(kind, 0, dst, src, c->WidthInBytes * c->Height, g_cur_dev, hStream);
        } else {
            uint32_t idx = g_cap_graph->count++;
            g_cap_graph->dev = g_cur_dev;
            gcl_graph_aux *a = &g_cap_graph->aux[idx];
            memset(a, 0, sizeof(*a));
            a->kind = 14;
            a->uc = (uint8_t)((st & 0xFU) | ((dt & 0xFU) << 4));
            a->dst = dst; a->src = src; a->len = c->WidthInBytes * c->Height;
            a->sp = (uint32_t)sp; a->dp = (uint32_t)dp; a->w = (uint32_t)c->WidthInBytes; a->h = (uint32_t)c->Height;
            if (st == 1 && dt == 2 && src && a->len > 0 && a->len <= (64ULL * 1024ULL * 1024ULL)) {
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
    int d = gcl_is_stream(hStream) ? ((const gcl_drv_stream *)hStream)->dev : g_cur_dev;
    return gcl_fill_dev_resource(d, res, type);
}
DLLEXPORT CUresult cuMemPrefetchAsync(CUdeviceptr devPtr, size_t count, CUdevice dstDevice, CUstream hStream) {
    (void)devPtr; (void)count; (void)dstDevice; (void)hStream;
    return CUDA_SUCCESS;
}

/* ===== P1: Module / Function / Library Introspection ===== */
DLLEXPORT CUresult cuFuncGetModule(CUmodule *hmod, CUfunction hfunc) {
    if (!hmod || !hfunc) return CUDA_ERROR_INVALID_VALUE;
    *hmod = (CUmodule)((gcl_drv_func *)hfunc)->mod;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuFuncIsLoaded(int *state, CUfunction function) {
    if (!state || !function) return CUDA_ERROR_INVALID_VALUE;
    *state = ((gcl_drv_func *)function)->prog_id ? 1 : 0; /* 1 = CU_FUNCTION_LOADING_STATE_LOADED */
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuFuncLoad(CUfunction function) {
    if (!function) return CUDA_ERROR_INVALID_VALUE;
    return ensure_prog_loaded((gcl_drv_func *)function);
}
DLLEXPORT CUresult cuFuncGetParamCount(int *count, CUfunction func) {
    if (!count || !func) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_func *fn = (gcl_drv_func *)func;
    int max_ord = -1;
    for (int i = 0; i < fn->nparams; i++) {
        if ((int)fn->kp[i].ord > max_ord) max_ord = (int)fn->kp[i].ord;
    }
    *count = (max_ord >= 0) ? (max_ord + 1) : 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuFuncGetParamInfo(CUfunction func, size_t paramIndex, size_t *paramOffset, size_t *paramSize) {
    if (!func) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_func *fn = (gcl_drv_func *)func;
    for (int i = 0; i < fn->nparams; i++) {
        if ((size_t)fn->kp[i].ord == paramIndex) {
            if (paramOffset) *paramOffset = (size_t)fn->kp[i].off;
            if (paramSize) *paramSize = (size_t)fn->kp[i].sz;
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
    gcl_drv_mod *m = (gcl_drv_mod *)lib;
    if (!m->cubin && m->comp_buf) mod_ensure_cubin(m);
    if (!m->cubin) { *count = 0; return CUDA_SUCCESS; }
    if (!m->sh_built) mod_build_sh_ht(m);
    *count = m->text_cnt;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuLibraryEnumerateKernels(CUfunction *kernels, unsigned int numKernels, CUmodule lib) {
    if (!lib || (numKernels && !kernels)) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_mod *m = (gcl_drv_mod *)lib;
    if (!m->cubin && m->comp_buf) mod_ensure_cubin(m);
    if (!m->cubin || !numKernels) return CUDA_SUCCESS;
    if (!m->sh_built) mod_build_sh_ht(m);
    const uint8_t *b = m->cubin;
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
        gcl_drv_mod *m = (gcl_drv_mod *)(*library);
        if (m->cubin && !m->owns_mem && m->cubin >= buf && m->cubin < buf + (size_t)fsz) {
            size_t copy_len = m->cubin_len ? m->cubin_len : (size_t)(buf + (size_t)fsz - m->cubin);
            if (m->cubin == buf) {
                m->cubin_len = copy_len;
                m->owns_mem = 1;
                buf = NULL; /* ownership transferred */
            } else {
                uint8_t *cp = (uint8_t *)malloc(copy_len);
                if (cp) {
                    memcpy(cp, m->cubin, copy_len);
                    m->cubin = cp;
                    m->cubin_len = copy_len;
                    m->owns_mem = 1;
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
    if (g_ndevs && g_devs[g_cur_dev].nbatch) flush_dev_batch(g_cur_dev);
    if (Height == 1 || dstPitch == Width) {
        return cuMemsetD8_v2(dstDevice, uc, Width * Height);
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
    if (g_capturing) {
        if (!Width || !Height) return CUDA_SUCCESS;
        if (Height == 1 || dstPitch == Width) gcl_capture_push_aux(4, uc, (uint64_t)dstDevice, 0, Width * Height, g_cur_dev, hStream);
        else gcl_capture_push_memset2d(4, (uint32_t)uc, (uint64_t)dstDevice, dstPitch, Width, Height, g_cur_dev, hStream);
        return CUDA_SUCCESS;
    }
    return cuMemsetD2D8_v2(dstDevice, dstPitch, uc, Width, Height);
}
DLLEXPORT CUresult cuMemsetD2D16_v2(CUdeviceptr dstDevice, size_t dstPitch, unsigned short us, size_t Width, size_t Height) {
    if (!Width || !Height) return CUDA_SUCCESS;
    if (g_ndevs && g_devs[g_cur_dev].nbatch) flush_dev_batch(g_cur_dev);
    if (Height == 1 || dstPitch == Width * 2) {
        return cuMemsetD16_v2(dstDevice, us, Width * Height);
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
    if (g_capturing) {
        if (!Width || !Height) return CUDA_SUCCESS;
        if (Height == 1 || dstPitch == Width * 2) gcl_capture_push_aux32(7, (uint32_t)us, (uint64_t)dstDevice, 0, Width * Height, g_cur_dev, hStream);
        else gcl_capture_push_memset2d(7, (uint32_t)us, (uint64_t)dstDevice, dstPitch, Width, Height, g_cur_dev, hStream);
        return CUDA_SUCCESS;
    }
    return cuMemsetD2D16_v2(dstDevice, dstPitch, us, Width, Height);
}
DLLEXPORT CUresult cuMemsetD2D32_v2(CUdeviceptr dstDevice, size_t dstPitch, unsigned int ui, size_t Width, size_t Height) {
    if (!Width || !Height) return CUDA_SUCCESS;
    if (g_ndevs && g_devs[g_cur_dev].nbatch) flush_dev_batch(g_cur_dev);
    if (Height == 1 || dstPitch == Width * 4) {
        return cuMemsetD32_v2(dstDevice, ui, Width * Height);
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
    if (g_capturing) {
        if (!Width || !Height) return CUDA_SUCCESS;
        if (Height == 1 || dstPitch == Width * 4) gcl_capture_push_aux32(8, ui, (uint64_t)dstDevice, 0, Width * Height, g_cur_dev, hStream);
        else gcl_capture_push_memset2d(8, ui, (uint64_t)dstDevice, dstPitch, Width, Height, g_cur_dev, hStream);
        return CUDA_SUCCESS;
    }
    return cuMemsetD2D32_v2(dstDevice, dstPitch, ui, Width, Height);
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
    size_t sp = c->srcPitch ? c->srcPitch : c->WidthInBytes;
    size_t sh = c->srcHeight ? c->srcHeight : c->Height;
    size_t dp = c->dstPitch ? c->dstPitch : c->WidthInBytes;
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
    if (g_capturing) {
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
DLLEXPORT CUresult cuGraphAddDependencies(CUgraph hGraph, const CUgraphNode *from, const CUgraphNode *to, size_t numDependencies) {
    (void)from; (void)to; (void)numDependencies;
    return hGraph ? CUDA_SUCCESS : CUDA_ERROR_INVALID_VALUE;
}
DLLEXPORT CUresult cuGraphAddDependencies_v2(CUgraph hGraph, const CUgraphNode *from, const CUgraphNode *to, const void *edgeData, size_t numDependencies) {
    (void)from; (void)to; (void)edgeData; (void)numDependencies;
    return hGraph ? CUDA_SUCCESS : CUDA_ERROR_INVALID_VALUE;
}
DLLEXPORT CUresult cuGraphRemoveDependencies(CUgraph hGraph, const CUgraphNode *from, const CUgraphNode *to, size_t numDependencies) {
    (void)from; (void)to; (void)numDependencies;
    return hGraph ? CUDA_SUCCESS : CUDA_ERROR_INVALID_VALUE;
}
DLLEXPORT CUresult cuGraphRemoveDependencies_v2(CUgraph hGraph, const CUgraphNode *from, const CUgraphNode *to, const void *edgeData, size_t numDependencies) {
    (void)from; (void)to; (void)edgeData; (void)numDependencies;
    return hGraph ? CUDA_SUCCESS : CUDA_ERROR_INVALID_VALUE;
}
DLLEXPORT CUresult cuGraphGetEdges(CUgraph hGraph, CUgraphNode *from, CUgraphNode *to, size_t *numEdges) {
    (void)from; (void)to;
    if (!hGraph || !numEdges) return CUDA_ERROR_INVALID_VALUE;
    *numEdges = 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphGetEdges_v2(CUgraph hGraph, CUgraphNode *from, CUgraphNode *to, void *edgeData, size_t *numEdges) {
    (void)from; (void)to; (void)edgeData;
    if (!hGraph || !numEdges) return CUDA_ERROR_INVALID_VALUE;
    *numEdges = 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphGetRootNodes(CUgraph hGraph, CUgraphNode *rootNodes, size_t *numRootNodes) {
    if (!hGraph || !numRootNodes) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (g->count == 0) {
        *numRootNodes = 0;
        return CUDA_SUCCESS;
    }
    if (rootNodes && *numRootNodes > 0) {
        rootNodes[0] = (CUgraphNode)&g->meta->refs[0];
    }
    *numRootNodes = 1;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphNodeGetDependencies(CUgraphNode hNode, CUgraphNode *dependencies, size_t *numDependencies) {
    (void)dependencies;
    if (!hNode || !numDependencies) return CUDA_ERROR_INVALID_VALUE;
    *numDependencies = 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphNodeGetDependencies_v2(CUgraphNode hNode, CUgraphNode *dependencies, void *edgeData, size_t *numDependencies) {
    (void)dependencies; (void)edgeData;
    if (!hNode || !numDependencies) return CUDA_ERROR_INVALID_VALUE;
    *numDependencies = 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphNodeGetDependentNodes(CUgraphNode hNode, CUgraphNode *dependentNodes, size_t *numDependentNodes) {
    (void)dependentNodes;
    if (!hNode || !numDependentNodes) return CUDA_ERROR_INVALID_VALUE;
    *numDependentNodes = 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphNodeGetDependentNodes_v2(CUgraphNode hNode, CUgraphNode *dependentNodes, void *edgeData, size_t *numDependentNodes) {
    (void)dependentNodes; (void)edgeData;
    if (!hNode || !numDependentNodes) return CUDA_ERROR_INVALID_VALUE;
    *numDependentNodes = 0;
    return CUDA_SUCCESS;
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
DLLEXPORT CUresult cuGraphNodeSetEnabled(CUgraphExec hGraphExec, CUgraphNode hNode, unsigned int isEnabled) {
    watch_va_init();
    if (g_watch_va) { fprintf(stderr, "[WVA API] cuGraphNodeSetEnabled en=%u\n", isEnabled); fflush(stderr); }
    if (!hGraphExec || !hNode) return CUDA_ERROR_INVALID_VALUE;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphNodeGetEnabled(CUgraphExec hGraphExec, CUgraphNode hNode, unsigned int *isEnabled) {
    if (!hGraphExec || !hNode || !isEnabled) return CUDA_ERROR_INVALID_VALUE;
    *isEnabled = 1U;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphDestroyNode(CUgraphNode hNode) {
    (void)hNode;
    return CUDA_SUCCESS;
}
static CUresult gcl_apply_memcpy3d_to_aux(gcl_graph_aux *a, const void *pCopy, int snapshot_h2d);
DLLEXPORT CUresult cuGraphAddMemcpyNode(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps, const void *copyParams, CUcontext ctx) {
    (void)deps; (void)ndeps; (void)ctx;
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
    g->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g };
    if (phGraphNode) *phGraphNode = (CUgraphNode)&g->meta->refs[idx];
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphAddMemsetNode(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps, const void *memsetParams, CUcontext ctx) {
    (void)deps; (void)ndeps; (void)ctx;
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
    g->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g };
    if (phGraphNode) *phGraphNode = (CUgraphNode)&g->meta->refs[idx];
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphAddEventRecordNode(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps, CUevent event) {
    (void)deps; (void)ndeps;
    if (!hGraph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (g->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    uint32_t idx = g->count++;
    gcl_graph_aux *a = &g->aux[idx];
    a->kind = 9; a->uc = 0; a->val32 = 0U; a->dst = (uint64_t)(uintptr_t)event; a->src = 0; a->len = 0;
    g->node_seg_start[idx] = 0xFFFFFFFFU;
    g->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g };
    if (phGraphNode) *phGraphNode = (CUgraphNode)&g->meta->refs[idx];
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphAddEventWaitNode(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps, CUevent event) {
    (void)deps; (void)ndeps;
    if (!hGraph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (g->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    uint32_t idx = g->count++;
    gcl_graph_aux *a = &g->aux[idx];
    a->kind = 10; a->uc = 0; a->val32 = 0U; a->dst = (uint64_t)(uintptr_t)event; a->src = 0; a->len = 0;
    g->node_seg_start[idx] = 0xFFFFFFFFU;
    g->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g };
    if (phGraphNode) *phGraphNode = (CUgraphNode)&g->meta->refs[idx];
    return CUDA_SUCCESS;
}

/* ===== CUDA 12.8 / 13.0 Graph Node, Clone, Capture, Memory Advice, Batch Copy, Texture/Array APIs ===== */
DLLEXPORT CUresult cuGraphAddKernelNode_v2(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps, const void *nodeParams) {
    (void)deps; (void)ndeps;
    if (!hGraph || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (g->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    uint32_t idx = g->count++;
    g->aux[idx].kind = 0;
    g->node_seg_start[idx] = 0xFFFFFFFFU;
    CUresult r = gcl_apply_kernel_node_params(g, idx, nodeParams, 1);
    if (r != CUDA_SUCCESS) { g->count--; return r; }
    g->meta->refs[idx] = (gcl_gnode_ref){ GCL_GNODE_MAGIC, idx, g };
    if (phGraphNode) *phGraphNode = (CUgraphNode)&g->meta->refs[idx];
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphClone(CUgraph *phGraphClone, CUgraph originalGraph) {
    if (!phGraphClone || !originalGraph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *src = (gcl_graph *)originalGraph;
    gcl_graph *dst = (gcl_graph *)calloc(1, sizeof(*dst));
    if (!dst) return CUDA_ERROR_OUT_OF_MEMORY;
    *dst = *src;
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
    (void)deps; (void)ndeps;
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
    } else if (a->kind == 1) { c->srcMemoryType = 2; c->srcDevice = (CUdeviceptr)a->src; c->dstMemoryType = 2; c->dstDevice = (CUdeviceptr)a->dst; }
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
        if (snapshot_h2d && st == 1 && dt == 2 && a->src && a->len > 0 && a->len <= (64ULL * 1024ULL * 1024ULL)) {
            uint8_t *snap = (uint8_t *)malloc(a->len);
            if (!snap) return CUDA_ERROR_OUT_OF_MEMORY;
            for (uint32_t y = 0; y < a->h; y++) {
                memcpy(snap + (size_t)y * a->w, (const uint8_t *)(uintptr_t)a->src + (size_t)y * a->sp, a->w);
            }
            a->src = (uint64_t)(uintptr_t)snap;
            a->sp = a->w;
            a->flags |= GCL_AUX_FLAG_OWNED_SRC;
        }
    } else if (st == 2 && dt == 2) { a->kind = 1; a->src = src; a->dst = dst; }
    else if (st == 2 && dt == 1) { a->kind = 2; a->src = src; a->dst = dst; }
    else {
        a->kind = 3; a->src = src; a->dst = dst;
        if (snapshot_h2d && a->src && a->len > 0 && a->len <= (64ULL * 1024ULL * 1024ULL)) {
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
    gcl_fill_memcpy3d_from_aux(&g->aux[ref->idx], nodeParams);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphMemcpyNodeSetParams(CUgraphNode hNode, const void *nodeParams) {
    if (!hNode || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    gcl_gnode_ref *ref = (gcl_gnode_ref *)hNode;
    if (ref->magic != GCL_GNODE_MAGIC || !ref->graph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)ref->graph;
    if (ref->idx >= g->count) return CUDA_ERROR_INVALID_VALUE;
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
        if (k != 1 && k != 2 && k != 3 && k != 14) return CUDA_ERROR_INVALID_VALUE;
    }
    gcl_graph_aux tmp_a;
    CUresult ar = gcl_apply_memcpy3d_to_aux(&tmp_a, copyParams, 1);
    if (ar != CUDA_SUCCESS) return ar;
    gcl_exec_invalidate_seg(ex, ref->idx);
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
    gcl_exec_invalidate_seg(ex, ref->idx);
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
    (void)deps; (void)ndeps;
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
    (void)deps; (void)ndeps;
    if (!hGraph) return CUDA_ERROR_INVALID_VALUE;
    gcl_graph *g = (gcl_graph *)hGraph;
    if (g->count >= GCL_MAX_GRAPH_NODES) return CUDA_ERROR_OUT_OF_MEMORY;
    uint32_t idx = g->count++;
    memset(&g->aux[idx], 0, sizeof(g->aux[idx]));
    g->aux[idx].kind = 13;
    g->aux[idx].dst = (uint64_t)dptr;
    g->node_seg_start[idx] = 0xFFFFFFFFU;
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
DLLEXPORT CUresult cuGraphAddNode(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, size_t ndeps, void *nodeParams) {
    if (!hGraph || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    /* CUgraphNodeParams: +0x00 int type, +0x08..+0x18 reserved[3], +0x18 union payload */
    int type = *(const int *)nodeParams;
    const uint8_t *u = (const uint8_t *)nodeParams + 0x18;
    if (type == 0) return cuGraphAddKernelNode_v2(phGraphNode, hGraph, deps, ndeps, u);
    if (type == 1) return cuGraphAddMemcpyNode(phGraphNode, hGraph, deps, ndeps, u + 8, NULL);
    if (type == 2) return cuGraphAddMemsetNode(phGraphNode, hGraph, deps, ndeps, u + 8, NULL);
    if (type == 3) return cuGraphAddHostNode(phGraphNode, hGraph, deps, ndeps, u);
    if (type == 4) return cuGraphAddChildGraphNode(phGraphNode, hGraph, deps, ndeps, *(const CUgraph *)u);
    if (type == 5) return cuGraphAddEmptyNode(phGraphNode, hGraph, deps, ndeps);
    if (type == 6) return cuGraphAddEventWaitNode(phGraphNode, hGraph, deps, ndeps, *(const CUevent *)u);
    if (type == 7) return cuGraphAddEventRecordNode(phGraphNode, hGraph, deps, ndeps, *(const CUevent *)u);
    if (type == 10) return cuGraphAddMemAllocNode(phGraphNode, hGraph, deps, ndeps, (void *)u);
    if (type == 11) return cuGraphAddMemFreeNode(phGraphNode, hGraph, deps, ndeps, *(const CUdeviceptr *)u);
    return cuGraphAddEmptyNode(phGraphNode, hGraph, deps, ndeps);
}
DLLEXPORT CUresult cuGraphAddNode_v2(CUgraphNode *phGraphNode, CUgraph hGraph, const CUgraphNode *deps, const void *depData, size_t ndeps, void *nodeParams) {
    (void)depData;
    return cuGraphAddNode(phGraphNode, hGraph, deps, ndeps, nodeParams);
}
DLLEXPORT CUresult cuGraphNodeSetParams(CUgraphNode hNode, void *nodeParams) {
    if (!hNode || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    int type = *(const int *)nodeParams;
    const uint8_t *u = (const uint8_t *)nodeParams + 0x18;
    if (type == 0) return cuGraphKernelNodeSetParams_v2(hNode, u);
    if (type == 1) return cuGraphMemcpyNodeSetParams(hNode, u + 8);
    if (type == 2) return cuGraphMemsetNodeSetParams(hNode, u + 8);
    if (type == 3) return cuGraphHostNodeSetParams(hNode, u);
    if (type == 6) return cuGraphEventWaitNodeSetEvent(hNode, *(const CUevent *)u);
    if (type == 7) return cuGraphEventRecordNodeSetEvent(hNode, *(const CUevent *)u);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuGraphExecNodeSetParams(CUgraphExec hGraphExec, CUgraphNode hNode, void *nodeParams) {
    if (!hGraphExec || !hNode || !nodeParams) return CUDA_ERROR_INVALID_VALUE;
    int type = *(const int *)nodeParams;
    const uint8_t *u = (const uint8_t *)nodeParams + 0x18;
    if (type == 0) return cuGraphExecKernelNodeSetParams_v2(hGraphExec, hNode, u);
    if (type == 1) return cuGraphExecMemcpyNodeSetParams(hGraphExec, hNode, u + 8, NULL);
    if (type == 2) return cuGraphExecMemsetNodeSetParams(hGraphExec, hNode, u + 8, NULL);
    if (type == 3) return cuGraphExecHostNodeSetParams(hGraphExec, hNode, u);
    if (type == 4) return cuGraphExecChildGraphNodeSetParams(hGraphExec, hNode, *(const CUgraph *)u);
    if (type == 6) return cuGraphExecEventWaitNodeSetEvent(hGraphExec, hNode, *(const CUevent *)u);
    if (type == 7) return cuGraphExecEventRecordNodeSetEvent(hGraphExec, hNode, *(const CUevent *)u);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamBeginCaptureToGraph(CUstream hStream, CUgraph hGraph, const CUgraphNode *deps, const void *depData, size_t ndeps, int mode) {
    (void)deps; (void)depData; (void)ndeps; (void)mode;
    if (!hGraph) return CUDA_ERROR_INVALID_VALUE;
    if (g_capturing) return (CUresult)900 /* CUDA_ERROR_STREAM_CAPTURE_UNSUPPORTED */;
    g_capturing = 1;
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
    if (captureStatus) *captureStatus = g_capturing ? 1 : 0;
    if (id_out) *id_out = g_capturing ? 1ULL : 0ULL;
    if (graph_out) *graph_out = g_capturing ? (CUgraph)g_cap_graph : NULL;
    if (deps_out) *deps_out = NULL;
    if (edgeData_out) *edgeData_out = NULL;
    if (ndeps_out) *ndeps_out = 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamUpdateCaptureDependencies(CUstream hStream, CUgraphNode *deps, size_t ndeps, unsigned int flags) {
    (void)hStream; (void)deps; (void)ndeps; (void)flags;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuStreamUpdateCaptureDependencies_v2(CUstream hStream, CUgraphNode *deps, const void *depData, size_t ndeps, unsigned int flags) {
    (void)hStream; (void)deps; (void)depData; (void)ndeps; (void)flags;
    return CUDA_SUCCESS;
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
DLLEXPORT CUresult cuMemAdvise_v2(CUdeviceptr devPtr, size_t count, int advice, struct { int type; int id; } location) {
    return cuMemAdvise(devPtr, count, advice, location.id);
}
DLLEXPORT CUresult cuMemPrefetchAsync_v2(CUdeviceptr devPtr, size_t count, struct { int type; int id; } location, unsigned int flags, CUstream hStream) {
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
DLLEXPORT CUresult cuMemcpy3DBatchAsync(size_t numOps, const void *opList, size_t *failIdx, unsigned long long flags, CUstream hStream) {
    (void)opList; (void)failIdx; (void)flags; (void)hStream;
    watch_va_init();
    if (g_watch_va) { fprintf(stderr, "[WVA API] cuMemcpy3DBatchAsync numOps=%zu\n", numOps); fflush(stderr); }
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuMemcpy3DPeer(const void *pCopy) { (void)pCopy; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuMemcpy3DPeerAsync(const void *pCopy, CUstream hStream) { (void)pCopy; (void)hStream; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuEventElapsedTime_v2(float *pMilliseconds, CUevent hStart, CUevent hEnd) { return cuEventElapsedTime(pMilliseconds, hStart, hEnd); }
DLLEXPORT CUresult cuMemAllocPitch_v2(CUdeviceptr *dptr, size_t *pPitch, size_t WidthInBytes, size_t Height, unsigned int ElementSizeBytes) {
    return cuMemAllocPitch(dptr, pPitch, WidthInBytes, Height, ElementSizeBytes);
}
DLLEXPORT CUresult cuPointerSetAttribute(const void *value, int attribute, CUdeviceptr ptr) { (void)value; (void)attribute; (void)ptr; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuCtxSetFlags(unsigned int flags) { (void)flags; return CUDA_SUCCESS; }
DLLEXPORT CUresult cuLibraryGetManaged(CUdeviceptr *dptr, size_t *bytes, CUmodule library, const char *name) {
    return cuModuleGetGlobal_v2(dptr, bytes, library, name);
}
typedef struct {
    uint8_t res_desc[80];
    uint8_t tex_desc[104];
    uint8_t view_desc[48];
    int has_view;
} gcl_tex_obj;
typedef struct {
    int     in_use;
    int     dev_idx;
    uint32_t tic_idx;
    uint32_t tsc_idx;
    uint8_t res_desc[80];
    uint8_t tex_desc[80];
    uint8_t view_desc[80];
    int     has_view;
} gcl_hw_tex_slot;
static gcl_hw_tex_slot g_hw_tex_slots[1024];

static void gcl_map_tex_format(uint32_t fmt, uint32_t ch, int norm_float, uint32_t *out_comp, uint32_t *out_dt, uint32_t *out_ebytes) {
    uint32_t comp = 0x0fU, dt = 7U, eb = 4U;
    if (ch < 1U) ch = 1U;
    if (ch > 4U) ch = 4U;
    switch (fmt) {
        case 0x20U:
            dt = 7U;
            if (ch == 1U) { comp = 0x0fU; eb = 4U; }
            else if (ch == 2U) { comp = 0x04U; eb = 8U; }
            else { comp = 0x01U; eb = 16U; }
            break;
        case 0x10U:
            dt = 7U;
            if (ch == 1U) { comp = 0x1bU; eb = 2U; }
            else if (ch == 2U) { comp = 0x0cU; eb = 4U; }
            else { comp = 0x03U; eb = 8U; }
            break;
        case 0x03U:
        case 0x0aU:
            dt = (fmt == 0x03U) ? 4U : 3U;
            if (ch == 1U) { comp = 0x0fU; eb = 4U; }
            else if (ch == 2U) { comp = 0x04U; eb = 8U; }
            else { comp = 0x01U; eb = 16U; }
            break;
        case 0x02U:
        case 0x09U:
            dt = norm_float ? ((fmt == 0x02U) ? 2U : 1U) : ((fmt == 0x02U) ? 4U : 3U);
            if (ch == 1U) { comp = 0x1bU; eb = 2U; }
            else if (ch == 2U) { comp = 0x0cU; eb = 4U; }
            else { comp = 0x03U; eb = 8U; }
            break;
        case 0x01U:
        case 0x08U:
        default:
            dt = norm_float ? ((fmt == 0x01U) ? 2U : 1U) : ((fmt == 0x01U) ? 4U : 3U);
            if (ch == 1U) { comp = 0x1dU; eb = 1U; }
            else if (ch == 2U) { comp = 0x18U; eb = 2U; }
            else { comp = 0x08U; eb = 4U; }
            break;
    }
    *out_comp = comp; *out_dt = dt; *out_ebytes = eb;
}

static uint32_t gcl_map_addr_mode(uint32_t m) {
    if (m == 1U) return 2U;
    if (m == 2U) return 1U;
    if (m == 3U) return 3U;
    return 0U;
}

DLLEXPORT CUresult cuTexObjectCreate(unsigned long long *pTexObject, const void *pResDesc, const void *pTexDesc, const void *pResViewDesc) {
    if (!pTexObject || !pResDesc || !pTexDesc) return CUDA_ERROR_INVALID_VALUE;
    ensure_cs();
    int d = g_cur_dev;
    uint32_t slot_idx = 0;
    EnterCriticalSection(&g_um_cs);
    for (uint32_t i = 1U; i < 1024U; i++) {
        if (!g_hw_tex_slots[i].in_use) {
            g_hw_tex_slots[i].in_use = 1;
            slot_idx = i;
            break;
        }
    }
    LeaveCriticalSection(&g_um_cs);
    if (!slot_idx) return CUDA_ERROR_OUT_OF_MEMORY;

    gcl_hw_tex_slot *s = &g_hw_tex_slots[slot_idx];
    s->dev_idx = d;
    s->tic_idx = slot_idx;
    s->tsc_idx = (slot_idx % 255U) + 1U;
    memcpy(s->res_desc, pResDesc, sizeof(s->res_desc));
    memcpy(s->tex_desc, pTexDesc, sizeof(s->tex_desc));
    s->has_view = 0;
    if (pResViewDesc) { memcpy(s->view_desc, pResViewDesc, sizeof(s->view_desc)); s->has_view = 1; }

    const uint8_t *rd = (const uint8_t *)pResDesc;
    const uint8_t *td = (const uint8_t *)pTexDesc;
    uint32_t resType = *(const uint32_t *)(rd + 0);
    uint32_t addrU = *(const uint32_t *)(td + 0);
    uint32_t addrV = *(const uint32_t *)(td + 4);
    uint32_t addrP = *(const uint32_t *)(td + 8);
    uint32_t filterMode = *(const uint32_t *)(td + 12);
    uint32_t texFlags = *(const uint32_t *)(td + 16);
    int readAsInt = (texFlags & 0x1U) != 0;
    int normCoords = (texFlags & 0x2U) != 0;

    uint32_t tic[8] = {0};
    uint32_t tsc[8] = {0};
    tsc[0] = gcl_map_addr_mode(addrU) | (gcl_map_addr_mode(addrV) << 3) | (gcl_map_addr_mode(addrP) << 6);
    uint32_t fhw = (filterMode == 1U) ? 2U : 1U;
    tsc[1] = fhw | (fhw << 4) | (1U << 6) | (!normCoords ? (1U << 25) : 0U);

    if (resType == 2U) {
        uint64_t devPtr = *(const uint64_t *)(rd + 8);
        uint32_t fmt = *(const uint32_t *)(rd + 16);
        uint32_t ch = *(const uint32_t *)(rd + 20);
        size_t szBytes = *(const size_t *)(rd + 24);
        uint32_t comp = 0, dt = 7, eb = 4;
        gcl_map_tex_format(fmt, ch, !readAsInt, &comp, &dt, &eb);
        uint64_t elems = eb ? (szBytes / eb) : 0;
        uint32_t w_m1 = (elems > 0) ? (uint32_t)(elems - 1ULL) : 0U;
        uint32_t oneSrc = (dt == 7U || dt == 1U || dt == 2U) ? 7U : 6U;
        tic[0] = (comp & 0x7FU) | (dt << 7) | (dt << 10) | (dt << 13) | (dt << 16)
               | (2U << 19)
               | ((ch >= 2U ? 3U : 0U) << 22)
               | ((ch >= 3U ? 4U : 0U) << 25)
               | ((ch >= 4U ? 5U : oneSrc) << 28);
        tic[1] = (uint32_t)(devPtr & 0xFFFFFFFFULL);
        tic[2] = (uint32_t)((devPtr >> 32) & 0xFFFFULL);
        tic[3] = (w_m1 >> 16) & 0xFFFFU;
        tic[4] = (w_m1 & 0xFFFFU) | (6U << 23);
        } else if (resType == 0U) { /* CU_RESOURCE_TYPE_ARRAY (2D & 3D) */
        typedef struct { size_t w, h, d; int fmt; unsigned int chans, flags; CUdeviceptr dptr; } _gcl_arr_view;
        const _gcl_arr_view *arr = *(const _gcl_arr_view *const *)(rd + 8);
        if (arr && arr->dptr) {
            uint32_t comp = 0, dt = 7, eb = 4;
            gcl_map_tex_format((uint32_t)arr->fmt, arr->chans, !readAsInt, &comp, &dt, &eb);
            uint32_t oneSrc = (dt == 7U || dt == 1U || dt == 2U) ? 7U : 6U;
            size_t width = arr->w ? arr->w : 1, height = arr->h ? arr->h : 1, depth = arr->d ? arr->d : 1;
            size_t pitch = width * (size_t)eb;
            tic[0] = (comp & 0x7FU) | (dt << 7) | (dt << 10) | (dt << 13) | (dt << 16)
                   | (2U << 19)
                   | ((arr->chans >= 2U ? 3U : 0U) << 22)
                   | ((arr->chans >= 3U ? 4U : 0U) << 25)
                   | ((arr->chans >= 4U ? 5U : oneSrc) << 28);
            tic[1] = (uint32_t)(arr->dptr & 0xFFFFFFE0ULL);
            tic[2] = (uint32_t)((arr->dptr >> 32) & 0xFFFFULL) | (2U << 21); /* SELECT_PITCH */
            tic[3] = (uint32_t)((pitch >> 5) & 0xFFFFU);
            uint32_t texType = (depth > 1) ? 2U /* THREE_D */ : 7U /* TWO_D_NO_MIPMAP */;
            tic[4] = ((uint32_t)(width - 1) & 0xFFFFU) | (texType << 23) | (7U << 29);
            tic[5] = ((uint32_t)(height - 1) & 0xFFFFU) | (((uint32_t)(depth - 1) & 0x3FFFU) << 16) | (normCoords ? (1U << 31) : 0U);
        }
    } else if (resType == 3U) {
        uint64_t devPtr = *(const uint64_t *)(rd + 8);
        uint32_t fmt = *(const uint32_t *)(rd + 16);
        uint32_t ch = *(const uint32_t *)(rd + 20);
        size_t width = *(const size_t *)(rd + 24);
        size_t height = *(const size_t *)(rd + 32);
        size_t pitch = *(const size_t *)(rd + 40);
        uint32_t comp = 0, dt = 7, eb = 4;
        gcl_map_tex_format(fmt, ch, !readAsInt, &comp, &dt, &eb);
        uint32_t oneSrc = (dt == 7U || dt == 1U || dt == 2U) ? 7U : 6U;
        tic[0] = (comp & 0x7FU) | (dt << 7) | (dt << 10) | (dt << 13) | (dt << 16)
               | (2U << 19)
               | ((ch >= 2U ? 3U : 0U) << 22)
               | ((ch >= 3U ? 4U : 0U) << 25)
               | ((ch >= 4U ? 5U : oneSrc) << 28);
        tic[1] = (uint32_t)(devPtr & 0xFFFFFFE0ULL);
        tic[2] = (uint32_t)((devPtr >> 32) & 0xFFFFULL) | (2U << 21);
        tic[3] = (uint32_t)((pitch >> 5) & 0xFFFFU);
        tic[4] = ((uint32_t)(width > 0 ? width - 1 : 0) & 0xFFFFU) | (7U << 23) | (7U << 29);
        tic[5] = ((uint32_t)(height > 0 ? height - 1 : 0) & 0xFFFFU) | (normCoords ? (1U << 31) : 0U);
    }

    if (d >= 0 && d < g_ndevs && g_devs[d].h != INVALID_HANDLE_VALUE && (resType == 0U || resType == 2U || resType == 3U)) {
        uint32_t blob[16];
        memcpy(blob, tic, 32);
        memcpy(blob + 8, tsc, 32);
        drv_req(g_devs[d].h, GCL6_OP_TEX_SET, s->tic_idx, s->tsc_idx, blob, 64, NULL, NULL);
    }

    *pTexObject = ((unsigned long long)s->tic_idx & 0xFFFFFULL) | (((unsigned long long)s->tsc_idx & 0xFFFULL) << 20);
    return CUDA_SUCCESS;
}
typedef struct { uint8_t res_desc[80]; uint32_t gcl_surf_tic_idx; int in_use; } gcl_surf_obj;
DLLEXPORT CUresult cuSurfObjectCreate(unsigned long long *pSurfObject, const void *pResDesc) {
    if (!pSurfObject || !pResDesc) return CUDA_ERROR_INVALID_VALUE;
    ensure_cs();
    int d = g_cur_dev;
    gcl_surf_obj *s = (gcl_surf_obj *)calloc(1, sizeof(*s));
    if (!s) return CUDA_ERROR_OUT_OF_MEMORY;
    memcpy(s->res_desc, pResDesc, sizeof(s->res_desc));
    /* Allocate a real hardware TIC slot (shared table) for bindless surface descriptors */
    uint32_t tic_idx = 0U;
    EnterCriticalSection(&g_um_cs);
    for (uint32_t i = 512U; i < 1024U; i++) {
        if (!g_hw_tex_slots[i].in_use) {
            g_hw_tex_slots[i].in_use = 1;
            g_hw_tex_slots[i].dev_idx = d;
            g_hw_tex_slots[i].tic_idx = i;
            memcpy(g_hw_tex_slots[i].res_desc, pResDesc, sizeof(g_hw_tex_slots[i].res_desc));
            tic_idx = i;
            break;
        }
    }
    LeaveCriticalSection(&g_um_cs);
    if (tic_idx && d >= 0 && d < g_ndevs && g_devs[d].h != INVALID_HANDLE_VALUE) {
        const uint8_t *rd = (const uint8_t *)pResDesc;
        uint32_t resType = *(const uint32_t *)(rd + 0);
        uint32_t tic[8] = {0}, tsc[8] = {0};
        if (resType == 0U) {
            typedef struct { size_t w, h, d; int fmt; unsigned int chans, flags; CUdeviceptr dptr; } _gcl_sarr;
            const _gcl_sarr *arr = *(const _gcl_sarr *const *)(rd + 8);
            if (arr && arr->dptr) {
                uint32_t comp = 0, dt = 7, eb = 4;
                gcl_map_tex_format((uint32_t)arr->fmt, arr->chans, 1, &comp, &dt, &eb);
                size_t pitch = (arr->w ? arr->w : 1) * (size_t)eb;
                tic[0] = (comp & 0x7FU) | (dt << 7) | (dt << 10) | (dt << 13) | (dt << 16) | (2U << 19) | (3U << 22) | (4U << 25) | (5U << 28);
                tic[1] = (uint32_t)(arr->dptr & 0xFFFFFFE0ULL);
                tic[2] = (uint32_t)((arr->dptr >> 32) & 0xFFFFULL) | (2U << 21);
                tic[3] = (uint32_t)((pitch >> 5) & 0xFFFFU);
                tic[4] = ((uint32_t)(arr->w > 0 ? arr->w - 1 : 0) & 0xFFFFU) | ((arr->d > 1 ? 2U : 7U) << 23) | (7U << 29);
                tic[5] = ((uint32_t)(arr->h > 0 ? arr->h - 1 : 0) & 0xFFFFU);
                uint32_t blob[16]; memcpy(blob, tic, 32); memcpy(blob + 8, tsc, 32);
                drv_req(g_devs[d].h, GCL6_OP_TEX_SET, tic_idx, 0U, blob, 64, NULL, NULL);
            }
        }
    }
    s->gcl_surf_tic_idx = tic_idx;
    s->in_use = 1;
    *pSurfObject = (unsigned long long)(uintptr_t)s;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuSurfObjectDestroy(unsigned long long surfObject) {
    gcl_surf_obj *s = (gcl_surf_obj *)(uintptr_t)surfObject;
    if (s) {
        if (s->gcl_surf_tic_idx >= 512U && s->gcl_surf_tic_idx < 1024U) {
            EnterCriticalSection(&g_um_cs);
            g_hw_tex_slots[s->gcl_surf_tic_idx].in_use = 0;
            LeaveCriticalSection(&g_um_cs);
        }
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
static gcl_hw_tex_slot *gcl_tex_lookup(unsigned long long texObject) {
    uint32_t idx = (uint32_t)(texObject & 0xFFFFFULL);
    if (idx >= 1U && idx < 1024U && g_hw_tex_slots[idx].in_use) return &g_hw_tex_slots[idx];
    return NULL;
}
DLLEXPORT CUresult cuTexObjectDestroy(unsigned long long texObject) {
    gcl_hw_tex_slot *s = gcl_tex_lookup(texObject);
    if (s) s->in_use = 0;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuTexObjectGetResourceDesc(void *pResDesc, unsigned long long texObject) {
    gcl_hw_tex_slot *s = gcl_tex_lookup(texObject);
    if (!s || !pResDesc) return CUDA_ERROR_INVALID_VALUE;
    memcpy(pResDesc, s->res_desc, sizeof(s->res_desc));
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuTexObjectGetTextureDesc(void *pTexDesc, unsigned long long texObject) {
    gcl_hw_tex_slot *s = gcl_tex_lookup(texObject);
    if (!s || !pTexDesc) return CUDA_ERROR_INVALID_VALUE;
    memcpy(pTexDesc, s->tex_desc, sizeof(s->tex_desc));
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuTexObjectGetResourceViewDesc(void *pResViewDesc, unsigned long long texObject) {
    gcl_hw_tex_slot *s = gcl_tex_lookup(texObject);
    if (!s || !pResViewDesc || !s->has_view) return CUDA_ERROR_INVALID_VALUE;
    memcpy(pResViewDesc, s->view_desc, sizeof(s->view_desc));
    return CUDA_SUCCESS;
}
typedef struct { size_t w, h, d; int fmt; unsigned int chans, flags; CUdeviceptr dptr; } gcl_array_t;
DLLEXPORT CUresult cuArrayCreate_v2(void **pHandle, const void *pAllocateArray) {
    if (!pHandle || !pAllocateArray) return CUDA_ERROR_INVALID_VALUE;
    const struct { size_t Width, Height; int Format; unsigned int NumChannels; } *a = pAllocateArray;
    gcl_array_t *arr = (gcl_array_t *)calloc(1, sizeof(*arr));
    if (!arr) return CUDA_ERROR_OUT_OF_MEMORY;
    arr->w = a->Width ? a->Width : 1; arr->h = a->Height ? a->Height : 1; arr->d = 1;
    arr->fmt = a->Format; arr->chans = a->NumChannels ? a->NumChannels : 1;
    size_t bpe = (arr->fmt == 0x20 || arr->fmt == 0x03 || arr->fmt == 0x0a) ? 4 : ((arr->fmt == 0x02 || arr->fmt == 0x09 || arr->fmt == 0x10) ? 2 : 1);
    cuMemAlloc_v2(&arr->dptr, arr->w * arr->h * bpe * arr->chans);
    *pHandle = arr;
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuArray3DCreate_v2(void **pHandle, const void *pAllocateArray) {
    if (!pHandle || !pAllocateArray) return CUDA_ERROR_INVALID_VALUE;
    const struct { size_t Width, Height, Depth; int Format; unsigned int NumChannels, Flags; } *a = pAllocateArray;
    gcl_array_t *arr = (gcl_array_t *)calloc(1, sizeof(*arr));
    if (!arr) return CUDA_ERROR_OUT_OF_MEMORY;
    arr->w = a->Width ? a->Width : 1; arr->h = a->Height ? a->Height : 1; arr->d = a->Depth ? a->Depth : 1;
    arr->fmt = a->Format; arr->chans = a->NumChannels ? a->NumChannels : 1; arr->flags = a->Flags;
    size_t bpe = (arr->fmt == 0x20 || arr->fmt == 0x03 || arr->fmt == 0x0a) ? 4 : ((arr->fmt == 0x02 || arr->fmt == 0x09 || arr->fmt == 0x10) ? 2 : 1);
    cuMemAlloc_v2(&arr->dptr, arr->w * arr->h * arr->d * bpe * arr->chans);
    *pHandle = arr;
    return CUDA_SUCCESS;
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

typedef struct { unsigned int num_levels; void *levels[16]; } gcl_mip_array_t;
DLLEXPORT CUresult cuMipmappedArrayCreate(void **pHandle, const void *pMipmappedArrayDesc, unsigned int numMipmapLevels) {
    if (!pHandle || !pMipmappedArrayDesc || !numMipmapLevels || numMipmapLevels > 16) return CUDA_ERROR_INVALID_VALUE;
    gcl_mip_array_t *m = (gcl_mip_array_t *)calloc(1, sizeof(*m));
    if (!m) return CUDA_ERROR_OUT_OF_MEMORY;
    m->num_levels = numMipmapLevels;
    struct { size_t Width, Height, Depth; int Format; unsigned int NumChannels, Flags; } d;
    memcpy(&d, pMipmappedArrayDesc, sizeof(d));
    for (unsigned int i = 0; i < numMipmapLevels; i++) {
        CUresult r = cuArray3DCreate_v2(&m->levels[i], &d);
        if (r != CUDA_SUCCESS) {
            for (unsigned int j = 0; j < i; j++) cuArrayDestroy(m->levels[j]);
            free(m);
            return r;
        }
        if (d.Width > 1) d.Width >>= 1;
        if (d.Height > 1) d.Height >>= 1;
        if (d.Depth > 1) d.Depth >>= 1;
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
typedef struct {
    uint64_t magic;
    uint64_t token;
    uint64_t base_va;
    uint64_t offset;
    uint64_t len;
    uint32_t dev;
    uint32_t reserved;
    uint8_t pad[16];
} gcl_ipc_mem_wire;

typedef struct {
    uint64_t magic;
    uint32_t dev;
    uint32_t flags;
    char name[48];
} gcl_ipc_ev_wire;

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
    gcl_ipc_mem_wire w;
    memset(&w, 0, sizeof(w));
    w.magic = 0x47434C4950434D31ULL;
    w.token = rep[2];
    w.base_va = rep[3];
    w.offset = off;
    w.len = rep[4];
    w.dev = (uint32_t)b->dev;
    memcpy(pHandle, &w, 64);
    return CUDA_SUCCESS;
}

static CUresult gcl_ipc_open_mem_ptr(CUdeviceptr *pdptr, const void *handlePtr, unsigned int Flags) {
    (void)Flags;
    if (!pdptr || !handlePtr) return CUDA_ERROR_INVALID_VALUE;
    gcl_ipc_mem_wire w;
    memcpy(&w, handlePtr, 64);
    if (w.magic != 0x47434C4950434D31ULL || w.token == 0ULL) return CUDA_ERROR_INVALID_VALUE;
    int dev = (w.dev < (uint32_t)g_ndevs) ? (int)w.dev : g_cur_dev;
    if (dev < 0 || dev >= g_ndevs) return CUDA_ERROR_INVALID_DEVICE;
    uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_IPC_IMPORT, w.token, 0,0,0,0,0 };
    uint64_t rep[8] = { 0 };
    if (!gcl_ipc_req(g_devs[dev].h, hdr, rep) || rep[2] == 0ULL) return CUDA_ERROR_INVALID_VALUE;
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
    LeaveCriticalSection(&g_cs);
    *pdptr = (CUdeviceptr)(rep[3] + w.offset);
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
    if (!ev->ipc_ev) {
        LONG seq = InterlockedIncrement(&g_ipc_ev_seq);
        snprintf(ev->ipc_name, sizeof(ev->ipc_name), "Local\\GclIpcEv_%lu_%ld", (unsigned long)GetCurrentProcessId(), (long)seq);
        ev->ipc_ev = CreateEventA(NULL, TRUE, ev->recorded ? TRUE : FALSE, ev->ipc_name);
        if (!ev->ipc_ev) return CUDA_ERROR_OUT_OF_MEMORY;
    }
    gcl_ipc_ev_wire w;
    memset(&w, 0, sizeof(w));
    w.magic = 0x47434C4950434531ULL;
    w.dev = (uint32_t)ev->dev;
    w.flags = ev->flags;
    strncpy(w.name, ev->ipc_name, sizeof(w.name) - 1);
    memcpy(pHandle, &w, 64);
    return CUDA_SUCCESS;
}
DLLEXPORT CUresult cuIpcOpenEventHandle_abi(CUevent *phEvent, GCL_CUipcHandle64 handle) {
    if (!phEvent) return CUDA_ERROR_INVALID_VALUE;
    gcl_ipc_ev_wire w;
    memcpy(&w, &handle, 64);
    if (w.magic != 0x47434C4950434531ULL || !w.name[0]) return CUDA_ERROR_INVALID_VALUE;
    HANDLE h = OpenEventA(EVENT_ALL_ACCESS, FALSE, w.name);
    if (!h) h = OpenEventA(SYNCHRONIZE | EVENT_MODIFY_STATE, FALSE, w.name);
    if (!h) return CUDA_ERROR_INVALID_VALUE;
    gcl_drv_event *ev = (gcl_drv_event *)calloc(1, sizeof(*ev));
    if (!ev) { CloseHandle(h); return CUDA_ERROR_OUT_OF_MEMORY; }
    ev->dev = (int)w.dev;
    ev->flags = w.flags;
    ev->ipc_ev = h;
    strncpy(ev->ipc_name, w.name, sizeof(ev->ipc_name) - 1);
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
    { NULL, NULL }
};

DLLEXPORT CUresult cuGetProcAddress(const char *symbol, void **pfn, int cudaVersion, uint64_t flags) {
    (void)flags;
    if (!symbol || !pfn) return CUDA_ERROR_INVALID_VALUE;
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
