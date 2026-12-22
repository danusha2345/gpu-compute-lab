#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include "gcl6_uapi.h"

extern int32_t gcl_cuda_rs_lz4_decompress(const uint8_t *src, size_t src_len, uint8_t *dst, size_t dst_len);
typedef struct { uint64_t fat_size; uint32_t magic; uint16_t version; uint16_t header_size; } gcl_rs_fatbin_hdr;
typedef struct { uint64_t payload_offset; uint64_t payload_size; uint64_t uncompressed_size; uint32_t header_size; uint32_t compressed_size; uint32_t arch; uint16_t kind; uint8_t compression; uint8_t has_elf_magic; } gcl_rs_fatbin_rec;
typedef struct { uint64_t sh_flags, sh_addr, sh_offset, sh_size, sh_addralign, sh_entsize; uint32_t sh_name, sh_type, sh_link, sh_info, index, _pad; } gcl_rs_elf64_sec;
typedef struct { uint32_t param_bytes, nparams, frame_sz, stack_sz, max_stack_sz, crs_sz, barriers, lmem_bytes; } gcl_rs_elf_info_summary;
typedef struct { int32_t cc_major, cc_minor, max_threads_per_sm, max_smem_per_sm, max_smem_optin, max_blocks_per_sm; } gcl_rs_arch_profile;
typedef struct { int32_t clk_khz, mclk_khz, sm_count, bus_width, l2_bytes, max_threads_per_sm, max_smem_per_sm, max_smem_optin, max_blocks_per_sm, cc_major, cc_minor; uint32_t bdf; } gcl_rs_dev_attr_info;
extern int32_t gcl_cuda_rs_fatbin_wrapper_target(const uint8_t *data, size_t len, uint64_t *out_ptr);
extern int32_t gcl_cuda_rs_fatbin_parse_header(const uint8_t *data, size_t len, gcl_rs_fatbin_hdr *out_hdr);
extern int32_t gcl_cuda_rs_fatbin_select_cubin(const uint8_t *data, size_t len, uint32_t max_arch, gcl_rs_fatbin_rec *out_rec);
extern int32_t gcl_cuda_rs_elf64_find_section(const uint8_t *elf, size_t elf_len, const uint8_t *name, size_t name_len, gcl_rs_elf64_sec *out_info);
extern int32_t gcl_cuda_rs_elf_info_parse_fn(const uint8_t *data, size_t len, uint32_t local_sz, void *out_params, uint32_t max_params, gcl_rs_elf_info_summary *out_summary);
extern int32_t gcl_cuda_rs_arch_profile_for_boot0(uint32_t boot0, gcl_rs_arch_profile *out_prof);
extern int32_t gcl_cuda_rs_format_gpu_name(uint16_t vid, uint16_t did, uint8_t *out_buf, size_t out_cap, int32_t *out_clk_khz, int32_t *out_mclk_khz);
extern int32_t gcl_cuda_rs_device_get_attribute(const gcl_rs_dev_attr_info *info, int32_t attrib);
extern void gcl_cuda_rs_pack_launch_params(uint8_t *out_params, size_t out_cap, const void *kparams, uint32_t nparams, const void *const *kernel_params, const void *const *extra, uint32_t *io_param_bytes);

#define DLLEXPORT __declspec(dllexport)
typedef int cudaError_t;
#define cudaSuccess 0
#define cudaErrorInvalidValue 1
#define cudaErrorMemoryAllocation 2

typedef struct { unsigned int x, y, z; } dim3;

struct cudaDeviceProp_min {
    char name[256];
    char uuid[16];
    char luid[8];
    unsigned int luidDeviceNodeMask;
    size_t totalGlobalMem;
    size_t sharedMemPerBlock;
    int regsPerBlock;
    int warpSize;
    size_t memPitch;
    int maxThreadsPerBlock;
    int maxThreadsDim[3];
    int maxGridSize[3];
    int clockRate;
    size_t totalConstMem;
    int major;
    int minor;
    uint8_t pad[128];
};

#define GCL_MAX_DEVS    8
#define GCL_MAX_BUFS    2048
#define GCL_MAX_PROGS   128U
#define GCL_MAX_BATCH   64U
#define GCL_MAX_STREAMS 64

struct gcl_win_buf { uint32_t id; uint64_t va; size_t len; int dev; int used; };
struct gcl_dev_ctx {
    HANDLE h;
    uint64_t hw_ready;
    uint64_t bar1_pa;
    uint64_t bar1_len;
    uint64_t bdf;
    uint32_t boot0;
    uint32_t pci_id;
    int sm_count;
    int l2_bytes;
    int bus_width;
    int clk_khz;
    int mclk_khz;
    int cc_major;
    int cc_minor;
    int max_threads_per_sm;
    int max_smem_per_sm;
    int max_smem_optin;
    int max_blocks_per_sm;
    char dev_name[256];
    int peer_enabled[GCL_MAX_DEVS];
};
struct gcl_event {
    LARGE_INTEGER ts;
    int recorded;
};
struct kparam { uint16_t ord, off, sz; };
typedef char gcl_rt_kparam_size_check[(sizeof(struct kparam) == 6) ? 1 : -1];
struct fatbin_rec {
    const uint8_t *fb;
    size_t fb_span;
    const uint8_t *cubin;
    size_t len;
    uint32_t resolved_arch;
    int owns_cubin;
};
struct gcl_kern {
    const void *host_fun;
    char dev_name[512];
    struct fatbin_rec *frec;
    const uint8_t *cubin;
    size_t cubin_len;
    uint32_t prog_id, regs, shmem, lmem, param_bytes;
    int nparams;
    struct kparam kp[64];
    int loaded;
    uint32_t loaded_arch;
};
struct call_cfg { dim3 grid, block; size_t shmem; void *stream; };
struct gcl_stream {
    int used;
    GCL6_LAUNCH_EX batch[GCL_MAX_BATCH];
    uint32_t nbatch;
};
struct gcl_graph {
    GCL6_LAUNCH_EX *ops;
    struct gcl_kern **kern;
    uint32_t nops, cap;
};

static struct gcl_dev_ctx g_devs[GCL_MAX_DEVS];
static int g_ndevs = 0;
static int g_cur_dev = 0;
static HANDLE g_h = INVALID_HANDLE_VALUE;
static uint64_t g_hw_ready = 0;
static CRITICAL_SECTION g_cs;
static int g_cs_init = 0;
static struct gcl_win_buf g_bufs[GCL_MAX_BUFS];
static struct gcl_kern g_kerns[2048];
static int g_nkerns = 0;
static struct gcl_kern *g_slot_owner[GCL_MAX_PROGS];
static uint32_t g_next_slot = 0;
static struct fatbin_rec *g_fatbins[128];
static int g_nfatbins = 0;
static struct gcl_stream g_streams[GCL_MAX_STREAMS];
static struct gcl_stream *g_default_stream = &g_streams[0];
static int g_capturing = 0;
static void *g_cap_stream = NULL;
static struct gcl_graph g_cap_buf;
static uintptr_t g_pin_uaddr = 0;
static size_t g_pin_len = 0;

static __declspec(thread) struct call_cfg g_cfg_stack[16];
static __declspec(thread) int g_cfg_sp = 0;

static void ensure_cs(void) {
    if (!g_cs_init) { InitializeCriticalSection(&g_cs); g_cs_init = 1; }
}

static int win_req3(uint64_t op, uint64_t a0, uint64_t a1, const void *put, uint32_t put_len, uint64_t *v2, uint64_t *v3) {
    uint64_t hdr[8] = { GCL6_MAGIC, op, a0, a1, 0, 0, 0, 0 };
    uint64_t rep[8] = { 0 };
    GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, (uint64_t)(uintptr_t)put, put_len, 0 };
    DWORD ret = 0;
    if (!DeviceIoControl(g_h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL))
        return -1;
    if (v2) *v2 = rep[2];
    if (v3) *v3 = rep[3];
    return 0;
}

static int win_req(uint64_t op, uint64_t a0, uint64_t *v2, uint64_t *v3) {
    return win_req3(op, a0, 0, NULL, 0, v2, v3);
}

static void select_dev_unlocked(int dev) {
    if (dev >= 0 && dev < g_ndevs) {
        g_cur_dev = dev;
        g_h = g_devs[dev].h;
        g_hw_ready = g_devs[dev].hw_ready;
    }
}

static int ensure_open(void) {
    ensure_cs();
    EnterCriticalSection(&g_cs);
    if (g_ndevs == 0) {
        const char *noboot = getenv("GCL6_NO_HW_BOOT");
        for (int i = 0; i < GCL_MAX_DEVS; i++) {
            char path[32];
            snprintf(path, sizeof(path), "\\\\.\\GclKmdf%d", i);
            HANDLE h = CreateFileA(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
            if (h == INVALID_HANDLE_VALUE && i == 0) {
                h = CreateFileA("\\\\.\\GclKmdf", GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
            }
            if (h == INVALID_HANDLE_VALUE) break;
            struct gcl_dev_ctx *dc = &g_devs[g_ndevs];
            memset(dc, 0, sizeof(*dc));
            dc->h = h;
            {
                uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_INIT, 65536, 0, 0, 0, 0, 0 }, rep[8] = { 0 };
                GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
                DWORD ret = 0;
                DeviceIoControl(h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL);
            }
            if (!noboot || noboot[0] != '1') {
                uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_HW_BOOT, 0, 0, 0, 0, 0, 0 }, rep[8] = { 0 };
                GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
                DWORD ret = 0;
                if (DeviceIoControl(h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL)) {
                    dc->hw_ready = rep[2];
                    if (getenv("GCL6_HW_DEBUG")) {
                        fprintf(stderr, "[gcl_cudart] dev=%d hw_boot ready=%llu stage=%llu rc=%lld\n",
                                g_ndevs, (unsigned long long)dc->hw_ready,
                                (unsigned long long)(rep[3] >> 32), (long long)(int32_t)(uint32_t)rep[3]);
                    }
                }
            }
            {
                uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_HW_INFO, 0, 0, 0, 0, 0, 0 }, rep[8] = { 0 };
                GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
                DWORD ret = 0;
                if (DeviceIoControl(h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL)) {
                    dc->bar1_pa = rep[5];
                    dc->bar1_len = rep[6];
                    dc->bdf = rep[7];
                }
            }
            {
                uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_READ_BOOT0, 0, 0, 0, 0, 0, 0 }, rep[8] = { 0 };
                GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
                DWORD ret = 0;
                if (DeviceIoControl(h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &ret, NULL)) {
                    dc->boot0 = (uint32_t)rep[2];
                    dc->pci_id = (uint32_t)rep[3];
                    dc->sm_count = (int)(uint32_t)rep[4];
                    dc->l2_bytes = (int)(uint32_t)rep[5];
                    dc->bus_width = (int)(uint32_t)rep[6];
                }
                gcl_rs_arch_profile ap = {0};
                gcl_cuda_rs_arch_profile_for_boot0(dc->boot0, &ap);
                dc->cc_major = ap.cc_major;
                dc->cc_minor = ap.cc_minor;
                dc->max_threads_per_sm = ap.max_threads_per_sm;
                dc->max_smem_per_sm = ap.max_smem_per_sm;
                dc->max_smem_optin = ap.max_smem_optin;
                dc->max_blocks_per_sm = ap.max_blocks_per_sm;
                uint16_t vid = (uint16_t)(dc->pci_id & 0xFFFFU);
                uint16_t did = (uint16_t)((dc->pci_id >> 16) & 0xFFFFU);
                int def_clk = 1700000, def_mclk = 9500000;
                gcl_cuda_rs_format_gpu_name(vid, did, (uint8_t *)dc->dev_name, sizeof(dc->dev_name), &def_clk, &def_mclk);
                dc->clk_khz = def_clk;
                dc->mclk_khz = def_mclk;
                if (dc->sm_count <= 0) dc->sm_count = 68;
                if (dc->l2_bytes <= 0) dc->l2_bytes = 4194304;
                if (dc->bus_width <= 0) dc->bus_width = 256;
            }
            g_ndevs++;
        }
        if (g_ndevs > 0) select_dev_unlocked(0);
    }
    LeaveCriticalSection(&g_cs);
    return g_ndevs > 0 ? 0 : -1;
}

static struct gcl_stream *get_stream(void *s) {
    if (!s || (uintptr_t)s == 1ULL) return g_default_stream;
    struct gcl_stream *st = (struct gcl_stream *)s;
    if (st >= g_streams && st < g_streams + GCL_MAX_STREAMS && st->used) return st;
    return g_default_stream;
}

static int gcl_flush_stream(struct gcl_stream *st) {
    if (!st || !st->nbatch) return 0;
    if (g_hw_ready && st->nbatch == 1) {
        DWORD ret = 0;
        st->nbatch = 0;
        if (!DeviceIoControl(g_h, IOCTL_GCL6_LAUNCH_EX, &st->batch[0], sizeof(st->batch[0]),
                             &st->batch[0], sizeof(st->batch[0]), &ret, NULL)) {
            uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_HW_STATUS, 0, 0, 0, 0, 0, 0 };
            uint64_t rep[8] = { 0 };
            GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
            DWORD r2 = 0;
            DeviceIoControl(g_h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &r2, NULL);
            fprintf(stderr, "[gcl_cudart] launch_ex fail ready=%llu rc=%d sem=%llu put=%u rl=%u exc=%08x st=%08x addr=%08x data=%08x\n",
                    (unsigned long long)rep[2], (int32_t)(uint32_t)rep[3],
                    (unsigned long long)rep[4], (uint32_t)rep[5], (uint32_t)(rep[5] >> 32),
                    (uint32_t)rep[6], (uint32_t)(rep[6] >> 32),
                    (uint32_t)rep[7], (uint32_t)(rep[7] >> 32));
            return -1;
        }
        return 0;
    }
    GCL6_LAUNCH_BATCH b;
    memset(&b, 0, sizeof(b));
    b.magic = GCL6_MAGIC;
    b.count = st->nbatch;
    b.pad = GCL6_LAUNCH_BATCH_SYNC;
    b.items_ptr = (uint64_t)(uintptr_t)st->batch;
    DWORD ret = 0;
    st->nbatch = 0;
    if (!DeviceIoControl(g_h, IOCTL_GCL6_LAUNCH_BATCH, &b, sizeof(b), &b, sizeof(b), &ret, NULL)) {
        if (g_hw_ready) {
            uint64_t hdr[8] = { GCL6_MAGIC, GCL6_OP_HW_STATUS, 0, 0, 0, 0, 0, 0 };
            uint64_t rep[8] = { 0 };
            GCL6_REQ_PKT pkt = { (uint64_t)(uintptr_t)hdr, 64, 0, (uint64_t)(uintptr_t)rep, 64, 0, 0, 0, 0 };
            DWORD r2 = 0;
            DeviceIoControl(g_h, IOCTL_GCL6_REQ, &pkt, sizeof(pkt), &pkt, sizeof(pkt), &r2, NULL);
            fprintf(stderr, "[gcl_cudart] launch_batch fail count=%u ready=%llu rc=%d sem=%llu put=%u rl=%u exc=%08x st=%08x addr=%08x data=%08x\n",
                    b.count, (unsigned long long)rep[2], (int32_t)(uint32_t)rep[3],
                    (unsigned long long)rep[4], (uint32_t)rep[5], (uint32_t)(rep[5] >> 32),
                    (uint32_t)rep[6], (uint32_t)(rep[6] >> 32),
                    (uint32_t)rep[7], (uint32_t)(rep[7] >> 32));
        }
        return -1;
    }
    return 0;
}

static int gcl_flush_all_streams(void) {
    int rc = 0;
    for (int i = 0; i < GCL_MAX_STREAMS; ++i) {
        if (g_streams[i].nbatch && gcl_flush_stream(&g_streams[i]) != 0) rc = -1;
    }
    return rc;
}

static struct gcl_win_buf *find_buf_dev(const void *p, int dev, uint64_t *off) {
    uint64_t a = (uint64_t)(uintptr_t)p;
    for (int i = 0; i < GCL_MAX_BUFS; i++) {
        if (g_bufs[i].used && g_bufs[i].dev == dev && a >= g_bufs[i].va && a < g_bufs[i].va + g_bufs[i].len) {
            if (off) *off = a - g_bufs[i].va;
            return &g_bufs[i];
        }
    }
    return NULL;
}

static struct gcl_win_buf *find_buf(const void *p, uint64_t *off) {
    struct gcl_win_buf *b = find_buf_dev(p, g_cur_dev, off);
    if (b) return b;
    for (int d = 0; d < g_ndevs; d++) {
        if (d == g_cur_dev) continue;
        b = find_buf_dev(p, d, off);
        if (b) return b;
    }
    return NULL;
}

static int gcl_lz4_decompress(const uint8_t *src, size_t src_len, uint8_t *dst, size_t dst_len) {
    return gcl_cuda_rs_lz4_decompress(src, src_len, dst, dst_len);
}

static uint32_t gcl_rt_cur_max_arch(void) {
    if (g_cur_dev >= 0 && g_cur_dev < g_ndevs && g_devs[g_cur_dev].cc_major > 0) {
        return (uint32_t)(g_devs[g_cur_dev].cc_major * 10 + g_devs[g_cur_dev].cc_minor);
    }
    return 86U;
}

static void resolve_fatbin_for_arch(struct fatbin_rec *rec, uint32_t max_arch) {
    if (!rec || !rec->fb || rec->fb_span < 16U) return;
    if (rec->cubin && rec->resolved_arch == max_arch) return;
    if (rec->owns_cubin && rec->cubin) {
        free((void *)rec->cubin);
    }
    rec->cubin = NULL;
    rec->len = 0;
    rec->owns_cubin = 0;
    rec->resolved_arch = max_arch;

    gcl_rs_fatbin_rec r = {0};
    if (!gcl_cuda_rs_fatbin_select_cubin(rec->fb, rec->fb_span, max_arch, &r)) return;
    const uint8_t *payload = rec->fb + (size_t)r.payload_offset;
    size_t psz = (size_t)r.payload_size;
    size_t uncomp = (size_t)r.uncompressed_size;
    if (r.has_elf_magic) {
        rec->cubin = payload;
        rec->len = psz;
    } else if (r.compression == 1U && uncomp > 0) {
        uint8_t *dec = (uint8_t *)malloc(uncomp);
        if (dec && gcl_lz4_decompress(payload, psz, dec, uncomp) == 0 &&
            uncomp >= 4 && memcmp(dec, "\x7f""ELF", 4) == 0) {
            rec->cubin = dec;
            rec->len = uncomp;
            rec->owns_cubin = 1;
        } else {
            free(dec);
        }
    }
}

static int load_kern(struct gcl_kern *k) {
    if (ensure_open() != 0) return -1;
    uint32_t max_arch = gcl_rt_cur_max_arch();
    if (k->frec) {
        resolve_fatbin_for_arch(k->frec, max_arch);
        k->cubin = k->frec->cubin;
        k->cubin_len = k->frec->len;
    }
    if (!k->cubin || k->cubin_len < 64) return -1;
    k->regs = 0; k->shmem = 0; k->lmem = 0; k->nparams = 0; k->param_bytes = 0;
    const uint8_t *b = k->cubin;
    size_t blen = k->cubin_len;
    char tname[540], sname[540], iname[540], c2name[540];
    int tn = snprintf(tname, sizeof(tname), ".text.%s", k->dev_name);
    int sn = snprintf(sname, sizeof(sname), ".nv.shared.%s", k->dev_name);
    int in = snprintf(iname, sizeof(iname), ".nv.info.%s", k->dev_name);
    int cn = snprintf(c2name, sizeof(c2name), ".nv.constant2.%s", k->dev_name);
    gcl_rs_elf64_sec sec;
    const uint8_t *text = NULL, *c2 = NULL;
    size_t text_sz = 0, c2_sz = 0;

    if (tn > 0 && gcl_cuda_rs_elf64_find_section(b, blen, (const uint8_t *)tname, (size_t)tn, &sec)) {
        text = b + sec.sh_offset;
        text_sz = (size_t)sec.sh_size;
        k->regs = sec.sh_info >> 24;
    }
    if (sn > 0 && gcl_cuda_rs_elf64_find_section(b, blen, (const uint8_t *)sname, (size_t)sn, &sec)) {
        k->shmem = (uint32_t)sec.sh_size;
    }
    if (cn > 0 && gcl_cuda_rs_elf64_find_section(b, blen, (const uint8_t *)c2name, (size_t)cn, &sec)) {
        c2 = b + sec.sh_offset;
        c2_sz = (size_t)sec.sh_size;
    }
    if (in > 0 && gcl_cuda_rs_elf64_find_section(b, blen, (const uint8_t *)iname, (size_t)in, &sec)) {
        gcl_rs_elf_info_summary sum = {0};
        if (gcl_cuda_rs_elf_info_parse_fn(b + sec.sh_offset, (size_t)sec.sh_size, 0U, k->kp, 64U, &sum)) {
            k->nparams = (int)sum.nparams;
            k->param_bytes = sum.param_bytes;
            if (sum.lmem_bytes) k->lmem = sum.lmem_bytes;
        }
    }
    if (!text) return -1;
    uint64_t slot = 0;
    if (c2 && c2_sz > 0 && c2_sz <= 4096 && text_sz <= 28672) {
        uint8_t *tmp = (uint8_t *)malloc(text_sz + c2_sz);
        if (!tmp) return -1;
        memcpy(tmp, text, text_sz);
        memcpy(tmp + text_sz, c2, c2_sz);
        int rc = win_req3(GCL6_OP_LOAD, 1, c2_sz, tmp, (uint32_t)(text_sz + c2_sz), &slot, NULL);
        free(tmp);
        if (rc != 0) return -1;
    } else {
        if (win_req3(GCL6_OP_LOAD, 1, 0, text, (uint32_t)text_sz, &slot, NULL) != 0) return -1;
    }
    k->prog_id = (uint32_t)slot;
    k->loaded = 1;
    k->loaded_arch = max_arch;
    if (k->prog_id >= 1 && k->prog_id <= GCL_MAX_PROGS) g_slot_owner[k->prog_id - 1] = k;
    g_next_slot++;
    return 0;
}

static int ensure_kern_slot(struct gcl_kern *k) {
    uint32_t cur_arch = gcl_rt_cur_max_arch();
    if (k->loaded && k->loaded_arch == cur_arch && k->prog_id >= 1 && k->prog_id <= GCL_MAX_PROGS && g_slot_owner[k->prog_id - 1] == k)
        return 0;
    uint32_t target_id = (g_next_slot % GCL_MAX_PROGS) + 1U;
    for (int s = 0; s < GCL_MAX_STREAMS; ++s) {
        if (!g_streams[s].nbatch) continue;
        for (uint32_t i = 0; i < g_streams[s].nbatch; ++i) {
            if (g_streams[s].batch[i].prog_id == target_id) {
                if (gcl_flush_stream(&g_streams[s]) != 0) return -1;
                break;
            }
        }
    }
    return load_kern(k);
}

DLLEXPORT void **__cudaRegisterFatBinary(void *fatCubin) {
    struct fatbin_rec *rec = (struct fatbin_rec *)calloc(1, sizeof(*rec));
    uint64_t fb_addr = 0;
    if (rec && fatCubin && gcl_cuda_rs_fatbin_wrapper_target((const uint8_t *)fatCubin, 16U, &fb_addr) && fb_addr) {
        const uint8_t *fb = (const uint8_t *)(uintptr_t)fb_addr;
        uint16_t hsz = (*(const uint32_t *)fb == 0xba55ed50U) ? *(const uint16_t *)(fb + 6) : 0U;
        uint64_t fsz = (hsz >= 16U) ? *(const uint64_t *)(fb + 8) : 0ULL;
        size_t span = (hsz >= 16U && fsz <= (size_t)-1 - hsz) ? ((size_t)hsz + (size_t)fsz) : 0U;
        gcl_rs_fatbin_hdr hdr = {0};
        if (span >= 16U && gcl_cuda_rs_fatbin_parse_header(fb, span, &hdr)) {
            rec->fb = fb;
            rec->fb_span = span;
            if (g_nfatbins < 128) {
                g_fatbins[g_nfatbins++] = rec;
            }
        }
    }
    return (void **)rec;
}
DLLEXPORT void __cudaRegisterFatBinaryEnd(void **h) { (void)h; }
DLLEXPORT void __cudaUnregisterFatBinary(void **h) {
    struct fatbin_rec *rec = (struct fatbin_rec *)h;
    if (rec) {
        for (int i = 0; i < g_nfatbins; ++i) {
            if (g_fatbins[i] == rec) g_fatbins[i] = NULL;
        }
        if (rec->owns_cubin && rec->cubin) free((void *)rec->cubin);
        free(rec);
    }
}
DLLEXPORT void __cudaRegisterFunction(void **h, const char *hostFun, char *deviceFun, const char *deviceName,
                                      int thread_limit, void *tid, void *bid, void *bDim, void *gDim, int *wSize) {
    (void)deviceFun; (void)thread_limit; (void)tid; (void)bid; (void)bDim; (void)gDim; (void)wSize;
    if (g_nkerns < 2048) {
        struct gcl_kern *k = &g_kerns[g_nkerns++];
        memset(k, 0, sizeof(*k));
        k->host_fun = hostFun;
        snprintf(k->dev_name, sizeof(k->dev_name), "%s", deviceName);
        struct fatbin_rec *rec = (struct fatbin_rec *)h;
        if (rec && rec->fb) { k->frec = rec; }
        else if (g_nfatbins > 0) { k->frec = g_fatbins[g_nfatbins - 1]; }
    }
}
DLLEXPORT void __cudaRegisterVar(void **h, char *hostVar, char *deviceAddress, const char *deviceName,
                                 int ext, size_t size, int constant, int global) {
    (void)h; (void)hostVar; (void)deviceAddress; (void)deviceName; (void)ext; (void)size; (void)constant; (void)global;
}
DLLEXPORT unsigned __cudaPushCallConfiguration(dim3 gridDim, dim3 blockDim, size_t sharedMem, void *stream) {
    if (g_cfg_sp < 16) g_cfg_stack[g_cfg_sp++] = (struct call_cfg){ gridDim, blockDim, sharedMem, stream };
    return 0;
}
DLLEXPORT cudaError_t __cudaPopCallConfiguration(dim3 *gridDim, dim3 *blockDim, size_t *sharedMem, void **stream) {
    if (g_cfg_sp <= 0) return cudaErrorInvalidValue;
    struct call_cfg c = g_cfg_stack[--g_cfg_sp];
    *gridDim = c.grid; *blockDim = c.block; *sharedMem = c.shmem; *stream = c.stream;
    return cudaSuccess;
}

DLLEXPORT cudaError_t cudaLaunchKernel(const void *func, dim3 gridDim, dim3 blockDim, void **args, size_t sharedMem, void *stream) {
    if (ensure_open() != 0) return cudaErrorInvalidValue;
    EnterCriticalSection(&g_cs);
    struct gcl_kern *k = NULL;
    for (int i = 0; i < g_nkerns; ++i) {
        if (g_kerns[i].host_fun == func) { k = &g_kerns[i]; break; }
    }
    if (!k || ensure_kern_slot(k) != 0) { LeaveCriticalSection(&g_cs); return cudaErrorInvalidValue; }
    if (g_capturing) {
        if (g_cap_buf.nops >= g_cap_buf.cap) {
            uint32_t ncap = g_cap_buf.cap ? g_cap_buf.cap * 2U : 256U;
            GCL6_LAUNCH_EX *nops = (GCL6_LAUNCH_EX *)realloc(g_cap_buf.ops, ncap * sizeof(*nops));
            struct gcl_kern **nk = (struct gcl_kern **)realloc(g_cap_buf.kern, ncap * sizeof(*nk));
            if (!nops || !nk) { LeaveCriticalSection(&g_cs); return cudaErrorMemoryAllocation; }
            g_cap_buf.ops = nops; g_cap_buf.kern = nk; g_cap_buf.cap = ncap;
        }
        g_cap_buf.kern[g_cap_buf.nops] = k;
        GCL6_LAUNCH_EX *ex = &g_cap_buf.ops[g_cap_buf.nops++];
        memset(ex, 0, sizeof(*ex));
        ex->magic = GCL6_MAGIC;
        ex->grid[0] = gridDim.x; ex->grid[1] = gridDim.y; ex->grid[2] = gridDim.z;
        ex->block[0] = blockDim.x; ex->block[1] = blockDim.y; ex->block[2] = blockDim.z;
        ex->shared_bytes = sharedMem ? (uint32_t)sharedMem : k->shmem;
        ex->regs = k->regs; ex->lmem_bytes = k->lmem; ex->prog_id = k->prog_id; ex->param_bytes = k->param_bytes;
        gcl_cuda_rs_pack_launch_params(ex->params, 384U, k->kp, (uint32_t)k->nparams, (const void *const *)args, NULL, &ex->param_bytes);
        LeaveCriticalSection(&g_cs);
        return cudaSuccess;
    }
    struct gcl_stream *st = get_stream(stream);
    GCL6_LAUNCH_EX *ex = &st->batch[st->nbatch++];
    memset(ex, 0, sizeof(*ex));
    ex->magic = GCL6_MAGIC;
    ex->grid[0] = gridDim.x; ex->grid[1] = gridDim.y; ex->grid[2] = gridDim.z;
    ex->block[0] = blockDim.x; ex->block[1] = blockDim.y; ex->block[2] = blockDim.z;
    ex->shared_bytes = sharedMem ? (uint32_t)sharedMem : k->shmem;
    ex->regs = k->regs; ex->lmem_bytes = k->lmem; ex->prog_id = k->prog_id; ex->param_bytes = k->param_bytes;
    gcl_cuda_rs_pack_launch_params(ex->params, 384U, k->kp, (uint32_t)k->nparams, (const void *const *)args, NULL, &ex->param_bytes);
    int rc = (st->nbatch == GCL_MAX_BATCH) ? gcl_flush_stream(st) : 0;
    LeaveCriticalSection(&g_cs);
    return rc == 0 ? cudaSuccess : cudaErrorInvalidValue;
}

DLLEXPORT cudaError_t cudaGetDeviceCount(int *count) {
    if (!count) return cudaErrorInvalidValue;
    if (ensure_open() != 0) { *count = 0; return cudaSuccess; }
    *count = g_ndevs;
    return cudaSuccess;
}
DLLEXPORT cudaError_t cudaSetDevice(int dev) {
    if (ensure_open() != 0 || dev < 0 || dev >= g_ndevs) return cudaErrorInvalidValue;
    EnterCriticalSection(&g_cs);
    gcl_flush_all_streams();
    select_dev_unlocked(dev);
    LeaveCriticalSection(&g_cs);
    return cudaSuccess;
}
DLLEXPORT cudaError_t cudaGetDevice(int *dev) {
    if (!dev) return cudaErrorInvalidValue;
    *dev = g_cur_dev;
    return cudaSuccess;
}
DLLEXPORT cudaError_t cudaDeviceSynchronize(void) {
    if (ensure_open() != 0) return cudaErrorInvalidValue;
    EnterCriticalSection(&g_cs);
    int rc = gcl_flush_all_streams();
    LeaveCriticalSection(&g_cs);
    return rc == 0 ? cudaSuccess : cudaErrorInvalidValue;
}
DLLEXPORT cudaError_t cudaStreamCreate(void **s) {
    ensure_cs(); EnterCriticalSection(&g_cs);
    for (int i = 1; i < GCL_MAX_STREAMS; ++i) {
        if (!g_streams[i].used) { memset(&g_streams[i], 0, sizeof(g_streams[i])); g_streams[i].used = 1; *s = &g_streams[i]; LeaveCriticalSection(&g_cs); return cudaSuccess; }
    }
    LeaveCriticalSection(&g_cs); return cudaErrorMemoryAllocation;
}
DLLEXPORT cudaError_t cudaStreamCreateWithFlags(void **s, unsigned int flags) { (void)flags; return cudaStreamCreate(s); }
DLLEXPORT cudaError_t cudaStreamDestroy(void *s) { (void)s; return cudaSuccess; }
DLLEXPORT cudaError_t cudaStreamSynchronize(void *s) {
    ensure_cs(); EnterCriticalSection(&g_cs);
    int rc = (!s || (uintptr_t)s == 1ULL) ? gcl_flush_all_streams() : gcl_flush_stream(get_stream(s));
    LeaveCriticalSection(&g_cs);
    return rc == 0 ? cudaSuccess : cudaErrorInvalidValue;
}
DLLEXPORT cudaError_t cudaMemGetInfo(size_t *freeB, size_t *totalB) {
    if (ensure_open() != 0) return cudaErrorInvalidValue;
    uint64_t tot = 0, fre = 0;
    if (win_req(GCL6_OP_MEM_INFO, 0, &tot, &fre) != 0) return cudaErrorInvalidValue;
    if (freeB) *freeB = (size_t)fre;
    if (totalB) *totalB = (size_t)tot;
    return cudaSuccess;
}
DLLEXPORT cudaError_t cudaGetDeviceProperties(struct cudaDeviceProp_min *prop, int dev) {
    if (!prop || ensure_open() != 0 || dev < 0 || dev >= g_ndevs) return cudaErrorInvalidValue;
    const struct gcl_dev_ctx *d = &g_devs[dev];
    memset(prop, 0, sizeof(*prop));
    snprintf(prop->name, sizeof(prop->name), "%s", d->dev_name[0] ? d->dev_name : "NVIDIA GPU");
    uint64_t tot = 0, fre = 0;
    EnterCriticalSection(&g_cs);
    int prev = g_cur_dev;
    select_dev_unlocked(dev);
    win_req(GCL6_OP_MEM_INFO, 0, &tot, &fre);
    select_dev_unlocked(prev);
    LeaveCriticalSection(&g_cs);
    prop->totalGlobalMem = (size_t)tot;
    prop->sharedMemPerBlock = 49152; prop->regsPerBlock = 65536; prop->warpSize = 32;
    prop->memPitch = 0x7fffffff;
    prop->maxThreadsPerBlock = 1024;
    prop->maxThreadsDim[0] = 1024; prop->maxThreadsDim[1] = 1024; prop->maxThreadsDim[2] = 64;
    prop->maxGridSize[0] = 0x7fffffff; prop->maxGridSize[1] = 65535; prop->maxGridSize[2] = 65535;
    prop->clockRate = d->clk_khz;
    prop->totalConstMem = 65536;
    prop->major = d->cc_major ? d->cc_major : 8;
    prop->minor = d->cc_major ? d->cc_minor : 6;
    return cudaSuccess;
}
DLLEXPORT cudaError_t cudaGetDeviceProperties_v2(struct cudaDeviceProp_min *prop, int dev) {
    return cudaGetDeviceProperties(prop, dev);
}
DLLEXPORT cudaError_t cudaMalloc(void **devPtr, size_t size) {
    if (!devPtr || ensure_open() != 0) return cudaErrorInvalidValue;
    if (!size) size = 16;
    uint64_t bid = 0, va = 0;
    EnterCriticalSection(&g_cs);
    if (win_req(GCL6_OP_ALLOC_VRAM, (uint64_t)size, &bid, NULL) != 0 || !bid ||
        win_req(GCL6_OP_BUF_VA, bid, &va, NULL) != 0) {
        LeaveCriticalSection(&g_cs); return cudaErrorMemoryAllocation;
    }
    for (int i = 0; i < GCL_MAX_BUFS; i++) {
        if (!g_bufs[i].used) {
            g_bufs[i] = (struct gcl_win_buf){ (uint32_t)bid, va, size, g_cur_dev, 1 };
            *devPtr = (void *)(uintptr_t)va;
            LeaveCriticalSection(&g_cs);
            return cudaSuccess;
        }
    }
    LeaveCriticalSection(&g_cs);
    return cudaErrorMemoryAllocation;
}
DLLEXPORT cudaError_t cudaFree(void *devPtr) {
    if (!devPtr || ensure_open() != 0) return cudaSuccess;
    uint64_t off = 0;
    EnterCriticalSection(&g_cs);
    struct gcl_win_buf *b = find_buf(devPtr, &off);
    if (b && off == 0) { win_req(GCL6_OP_FREE, b->id, NULL, NULL); b->used = 0; }
    LeaveCriticalSection(&g_cs);
    return cudaSuccess;
}
DLLEXPORT cudaError_t cudaMallocHost(void **ptr, size_t size) {
    if (!ptr || ensure_open() != 0) return cudaErrorInvalidValue;
    size_t asz = ((size ? size : 4096) + 4095) & ~(size_t)4095;
    void *p = _aligned_malloc(asz, 4096);
    if (!p) return cudaErrorMemoryAllocation;
    memset(p, 0, asz);
    if (!g_pin_len && asz <= (64ULL << 20)) {
        uint64_t pva = 0;
        if (win_req3(GCL6_OP_PIN_USER, (uint64_t)(uintptr_t)p, (uint64_t)asz, NULL, 0, &pva, NULL) == 0) {
            g_pin_uaddr = (uintptr_t)p; g_pin_len = asz;
        }
    }
    *ptr = p;
    return cudaSuccess;
}
DLLEXPORT cudaError_t cudaHostAlloc(void **ptr, size_t size, unsigned int flags) {
    (void)flags;
    return cudaMallocHost(ptr, size);
}
DLLEXPORT cudaError_t cudaFreeHost(void *ptr) {
    if ((uintptr_t)ptr == g_pin_uaddr && g_pin_len) {
        win_req3(GCL6_OP_UNPIN_USER, (uint64_t)(uintptr_t)ptr, 0, NULL, 0, NULL, NULL);
        g_pin_uaddr = 0; g_pin_len = 0;
    }
    _aligned_free(ptr);
    return cudaSuccess;
}
DLLEXPORT cudaError_t cudaMemcpy(void *dst, const void *src, size_t count, int kind) {
    (void)kind;
    if (!count || ensure_open() != 0) return count ? cudaErrorInvalidValue : cudaSuccess;
    cudaDeviceSynchronize();
    uint64_t od = 0, os = 0;
    struct gcl_win_buf *bd = find_buf(dst, &od);
    struct gcl_win_buf *bs = find_buf(src, &os);
    if (bd && !bs) {
        size_t done = 0;
        while (done < count) {
            size_t ch = (count - done) > (64ULL << 20) ? (64ULL << 20) : (count - done);
            GCL6_VRAM_XFER xf = { GCL6_MAGIC, bd->id, GCL6_XFER_STAGE_H2D, od + done, ch, (uint64_t)(uintptr_t)((const uint8_t *)src + done), 0 };
            DWORD ret = 0;
            if (!DeviceIoControl(g_h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL)) return cudaErrorInvalidValue;
            done += ch;
        }
        return cudaSuccess;
    }
    if (bs && !bd) {
        size_t done = 0;
        while (done < count) {
            size_t ch = (count - done) > (64ULL << 20) ? (64ULL << 20) : (count - done);
            GCL6_VRAM_XFER xf = { GCL6_MAGIC, bs->id, GCL6_XFER_STAGE_D2H, os + done, ch, (uint64_t)(uintptr_t)((uint8_t *)dst + done), 0 };
            DWORD ret = 0;
            if (!DeviceIoControl(g_h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL)) return cudaErrorInvalidValue;
            done += ch;
        }
        return cudaSuccess;
    }
    if (bs && bd && g_hw_ready) {
        GCL6_VRAM_XFER xf = { GCL6_MAGIC, bs->id, 5U, os, count, (uint64_t)(uintptr_t)dst, 0 };
        DWORD ret = 0;
        if (!DeviceIoControl(g_h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL))
            return cudaErrorInvalidValue;
        return cudaSuccess;
    }
    memcpy(dst, src, count);
    return cudaSuccess;
}
DLLEXPORT cudaError_t cudaMemcpyAsync(void *dst, const void *src, size_t count, int kind, void *stream) {
    (void)stream;
    return cudaMemcpy(dst, src, count, kind);
}
DLLEXPORT cudaError_t cudaGetLastError(void) { return cudaSuccess; }
DLLEXPORT cudaError_t cudaPeekAtLastError(void) { return cudaSuccess; }
DLLEXPORT cudaError_t cudaDeviceReset(void) { return cudaDeviceSynchronize(); }
DLLEXPORT cudaError_t cudaDeviceGetAttribute(int *value, int attr, int device) {
    if (!value || ensure_open() != 0 || device < 0 || device >= g_ndevs) return cudaErrorInvalidValue;
    const struct gcl_dev_ctx *d = &g_devs[device];
    gcl_rs_dev_attr_info info = {
        d->clk_khz, d->mclk_khz, d->sm_count, d->bus_width, d->l2_bytes,
        d->max_threads_per_sm, d->max_smem_per_sm, d->max_smem_optin, d->max_blocks_per_sm,
        d->cc_major, d->cc_minor, (uint32_t)d->bdf
    };
    *value = gcl_cuda_rs_device_get_attribute(&info, attr);
    return cudaSuccess;
}
DLLEXPORT const char *cudaGetErrorString(cudaError_t err) { return err == 0 ? "no error" : "GCL6-Win error"; }

/* ===== Multi-GPU P2P API ===== */
DLLEXPORT cudaError_t cudaDeviceCanAccessPeer(int *canAccessPeer, int device, int peerDevice) {
    if (!canAccessPeer || ensure_open() != 0) return cudaErrorInvalidValue;
    if (device < 0 || device >= g_ndevs || peerDevice < 0 || peerDevice >= g_ndevs) return cudaErrorInvalidValue;
    *canAccessPeer = (device != peerDevice) ? 1 : 0;
    return cudaSuccess;
}
DLLEXPORT cudaError_t cudaDeviceEnablePeerAccess(int peerDevice, unsigned int flags) {
    (void)flags;
    if (ensure_open() != 0 || peerDevice < 0 || peerDevice >= g_ndevs || peerDevice == g_cur_dev)
        return cudaErrorInvalidValue;
    g_devs[g_cur_dev].peer_enabled[peerDevice] = 1;
    return cudaSuccess;
}
DLLEXPORT cudaError_t cudaDeviceDisablePeerAccess(int peerDevice) {
    if (ensure_open() != 0 || peerDevice < 0 || peerDevice >= g_ndevs) return cudaErrorInvalidValue;
    g_devs[g_cur_dev].peer_enabled[peerDevice] = 0;
    return cudaSuccess;
}
struct p2p_worker_arg {
    HANDLE hDst;
    uint32_t dstId;
    uint64_t dstOff;
    uint8_t *buf;
    size_t len;
    int ok;
};

static DWORD WINAPI p2p_h2d_proc(LPVOID p) {
    struct p2p_worker_arg *a = (struct p2p_worker_arg *)p;
    GCL6_VRAM_XFER xh = { GCL6_MAGIC, a->dstId, GCL6_XFER_STAGE_H2D, a->dstOff, a->len, (uint64_t)(uintptr_t)a->buf, 0 };
    DWORD r = 0;
    a->ok = DeviceIoControl(a->hDst, IOCTL_GCL6_VRAM_XFER, &xh, sizeof(xh), &xh, sizeof(xh), &r, NULL) ? 1 : 0;
    return 0;
}

DLLEXPORT cudaError_t cudaMemcpyPeer(void *dst, int dstDevice, const void *src, int srcDevice, size_t count) {
    if (!count || ensure_open() != 0) return count ? cudaErrorInvalidValue : cudaSuccess;
    if (srcDevice < 0 || srcDevice >= g_ndevs || dstDevice < 0 || dstDevice >= g_ndevs) return cudaErrorInvalidValue;
    cudaDeviceSynchronize();
    uint64_t os = 0, od = 0;
    struct gcl_win_buf *bs = find_buf_dev(src, srcDevice, &os);
    struct gcl_win_buf *bd = find_buf_dev(dst, dstDevice, &od);
    if (!bs || !bd) return cudaErrorInvalidValue;
    if (srcDevice == dstDevice) {
        GCL6_VRAM_XFER xf = { GCL6_MAGIC, bs->id, 5U, os, count, (uint64_t)(uintptr_t)dst, 0 };
        DWORD ret = 0;
        return DeviceIoControl(g_devs[srcDevice].h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL)
            ? cudaSuccess : cudaErrorInvalidValue;
    }
    /* Double-buffered overlapped zero-copy MDL P2P: overlaps GPU src D2H(i+1) with GPU dst H2D(i) */
    const size_t chunkCap = (15ULL << 20);
    size_t bufSz = (count < chunkCap) ? count : chunkCap;
    size_t allocSz = (bufSz + 4095) & ~(size_t)4095;
    uint8_t *stg[2];
    stg[0] = (uint8_t *)_aligned_malloc(allocSz, 4096);
    stg[1] = (count > bufSz) ? (uint8_t *)_aligned_malloc(allocSz, 4096) : NULL;
    if (!stg[0] || (count > bufSz && !stg[1])) {
        _aligned_free(stg[0]); _aligned_free(stg[1]);
        return cudaErrorMemoryAllocation;
    }
    cudaError_t rc = cudaSuccess;
    if (!stg[1]) {
        GCL6_VRAM_XFER xd = { GCL6_MAGIC, bs->id, GCL6_XFER_STAGE_D2H, os, count, (uint64_t)(uintptr_t)stg[0], 0 };
        GCL6_VRAM_XFER xh = { GCL6_MAGIC, bd->id, GCL6_XFER_STAGE_H2D, od, count, (uint64_t)(uintptr_t)stg[0], 0 };
        DWORD r1 = 0, r2 = 0;
        if (!DeviceIoControl(g_devs[srcDevice].h, IOCTL_GCL6_VRAM_XFER, &xd, sizeof(xd), &xd, sizeof(xd), &r1, NULL) ||
            !DeviceIoControl(g_devs[dstDevice].h, IOCTL_GCL6_VRAM_XFER, &xh, sizeof(xh), &xh, sizeof(xh), &r2, NULL)) {
            rc = cudaErrorInvalidValue;
        }
    } else {
        size_t done = 0;
        int cur = 0;
        HANDLE prevTh = NULL;
        struct p2p_worker_arg wa = { 0 };
        while (done < count) {
            size_t ch = ((count - done) > bufSz) ? bufSz : (count - done);
            GCL6_VRAM_XFER xd = { GCL6_MAGIC, bs->id, GCL6_XFER_STAGE_D2H, os + done, ch, (uint64_t)(uintptr_t)stg[cur], 0 };
            DWORD r1 = 0;
            if (!DeviceIoControl(g_devs[srcDevice].h, IOCTL_GCL6_VRAM_XFER, &xd, sizeof(xd), &xd, sizeof(xd), &r1, NULL)) {
                rc = cudaErrorInvalidValue;
                break;
            }
            if (prevTh) {
                WaitForSingleObject(prevTh, INFINITE);
                CloseHandle(prevTh);
                prevTh = NULL;
                if (!wa.ok) { rc = cudaErrorInvalidValue; break; }
            }
            wa.hDst = g_devs[dstDevice].h;
            wa.dstId = bd->id;
            wa.dstOff = od + done;
            wa.buf = stg[cur];
            wa.len = ch;
            wa.ok = 0;
            prevTh = CreateThread(NULL, 0, p2p_h2d_proc, &wa, 0, NULL);
            if (!prevTh) {
                p2p_h2d_proc(&wa);
                if (!wa.ok) { rc = cudaErrorInvalidValue; break; }
            }
            done += ch;
            cur ^= 1;
        }
        if (prevTh) {
            WaitForSingleObject(prevTh, INFINITE);
            CloseHandle(prevTh);
            if (!wa.ok) rc = cudaErrorInvalidValue;
        }
    }
    _aligned_free(stg[0]);
    _aligned_free(stg[1]);
    return rc;
}
DLLEXPORT cudaError_t cudaMemcpyPeerAsync(void *dst, int dstDevice, const void *src, int srcDevice, size_t count, void *stream) {
    (void)stream;
    return cudaMemcpyPeer(dst, dstDevice, src, srcDevice, count);
}

/* ===== CUDA Events API ===== */
DLLEXPORT cudaError_t cudaEventCreate(void **event) {
    if (!event) return cudaErrorInvalidValue;
    struct gcl_event *ev = (struct gcl_event *)calloc(1, sizeof(*ev));
    if (!ev) return cudaErrorMemoryAllocation;
    *event = ev;
    return cudaSuccess;
}
DLLEXPORT cudaError_t cudaEventCreateWithFlags(void **event, unsigned int flags) {
    (void)flags;
    return cudaEventCreate(event);
}
DLLEXPORT cudaError_t cudaEventDestroy(void *event) {
    free(event);
    return cudaSuccess;
}
DLLEXPORT cudaError_t cudaEventRecord(void *event, void *stream) {
    if (!event) return cudaErrorInvalidValue;
    cudaStreamSynchronize(stream);
    QueryPerformanceCounter(&((struct gcl_event *)event)->ts);
    ((struct gcl_event *)event)->recorded = 1;
    return cudaSuccess;
}
DLLEXPORT cudaError_t cudaEventSynchronize(void *event) {
    (void)event;
    return cudaDeviceSynchronize();
}
DLLEXPORT cudaError_t cudaEventElapsedTime(float *ms, void *start, void *end) {
    if (!ms || !start || !end) return cudaErrorInvalidValue;
    struct gcl_event *a = (struct gcl_event *)start;
    struct gcl_event *b = (struct gcl_event *)end;
    if (!a->recorded || !b->recorded) return cudaErrorInvalidValue;
    LARGE_INTEGER freq;
    QueryPerformanceFrequency(&freq);
    *ms = (float)((double)(b->ts.QuadPart - a->ts.QuadPart) * 1000.0 / (double)freq.QuadPart);
    return cudaSuccess;
}

/* ===== Fast GPU cudaMemset (log-doubling D2D inside GDDR6X VRAM) ===== */
DLLEXPORT cudaError_t cudaMemset(void *devPtr, int value, size_t count) {
    if (!devPtr || !count) return cudaSuccess;
    if (ensure_open() != 0) return cudaErrorInvalidValue;
    cudaDeviceSynchronize();
    uint64_t off = 0;
    struct gcl_win_buf *b = find_buf(devPtr, &off);
    if (!b) return cudaErrorInvalidValue;
    if (!g_hw_ready || count < 64) {
        uint8_t *tmp = (uint8_t *)malloc(count);
        if (!tmp) return cudaErrorMemoryAllocation;
        memset(tmp, value, count);
        cudaError_t rc = cudaMemcpy(devPtr, tmp, count, 1);
        free(tmp);
        return rc;
    }
    size_t seed = (count < 4096) ? (count & ~(size_t)15) : 4096;
    uint8_t *tmp = (uint8_t *)malloc(seed);
    if (!tmp) return cudaErrorMemoryAllocation;
    memset(tmp, value, seed);
    cudaError_t rc = cudaMemcpy(devPtr, tmp, seed, 1);
    free(tmp);
    if (rc != cudaSuccess) return rc;
    size_t filled = seed;
    while (filled < count) {
        size_t step = (count - filled < filled) ? (count - filled) : filled;
        step &= ~(size_t)15;
        if (!step) break;
        GCL6_VRAM_XFER xf = { GCL6_MAGIC, b->id, 5U, off, step, (uint64_t)(uintptr_t)((uint8_t *)devPtr + filled), 0 };
        DWORD ret = 0;
        if (!DeviceIoControl(g_h, IOCTL_GCL6_VRAM_XFER, &xf, sizeof(xf), &xf, sizeof(xf), &ret, NULL))
            return cudaErrorInvalidValue;
        filled += step;
    }
    return cudaSuccess;
}
DLLEXPORT cudaError_t cudaMemsetAsync(void *devPtr, int value, size_t count, void *stream) {
    (void)stream;
    return cudaMemset(devPtr, value, count);
}
