#include <ntddk.h>

typedef UINT8  u8;
typedef UINT32 u32;
typedef UINT64 u64;
typedef INT32  s32;
typedef UCHAR  gcl_bool;

#pragma function(memcpy, memset, memcmp)

void * __cdecl memcpy(void *dst, const void *src, size_t n)
{
    u8 *d = (u8 *)dst;
    const u8 *s = (const u8 *)src;
    while (n--) *d++ = *s++;
    return dst;
}

void * __cdecl memset(void *dst, int c, size_t n)
{
    u8 *d = (u8 *)dst;
    while (n--) *d++ = (u8)c;
    return dst;
}

int __cdecl memcmp(const void *a, const void *b, size_t n)
{
    const u8 *p = (const u8 *)a;
    const u8 *q = (const u8 *)b;
    while (n--) {
        if (*p != *q) return (*p < *q) ? -1 : 1;
        p++; q++;
    }
    return 0;
}

/* Forward hooks implemented in driver.c */
u32  GclWinEngineRead(void *port, u32 reg);
void GclWinEngineWrite(void *port, u32 reg, u32 value);
int  GclWinEngineMaster(void *port, gcl_bool on);
u64  GclWinEngineTime(void);
void GclWinEngineWait(u32 us);
int  GclWinLivePlatform(void *port, u64 *out);
int  GclWinLiveLaunch(void *port, u32 lo, u32 hi);
void GclWinLiveSync(void *port, u32 op);
void GclWinSeqTrace(void *port, u32 index, u32 op, u32 addr);
int  GclWinSeqCore(void *port, u32 op);
u32  GclWinSeqReg(void *port, u32 addr);
int  GclWinSeqPut(void *port, u32 addr, u32 value);
int  GclWinVmRoot(void *port, u64 *out);
void GclWinVmRecord(void *port, const u32 *words);
int  GclWinPraminOpen(void *port, u64 a, u64 b, u32 write, u32 methods);
int  GclWinPraminIo(void *port, u32 op, u32 slot, u8 *buf);
int  GclWinGrPrepare(void *port, u64 pa, u64 bytes, const u32 *sizes, u32 mapped);
int  GclWinGrRestore(void *port);
int  GclWinGrEvent(void *port, u32 phase, u32 runlist);
int  GclWinCeData(void *port, u64 pa, u32 pages);
int  GclWinCeReady(void *port, u64 *method);
int  GclWinCeRun(void *port, u32 runlist, u32 jobs, u32 depth);
int  GclWinCeRestore(void *port);
int  GclWinRmTake(void *port, u32 *cmd, u8 **buf, u32 *len);
void GclWinRmDone(void *port, s32 rc, u32 nv_status, u32 out_len);

u32  gcl_engine_read(void *port, u32 reg) { return GclWinEngineRead(port, reg); }
void gcl_engine_write(void *port, u32 reg, u32 value) { GclWinEngineWrite(port, reg, value); }
int  gcl_engine_master(void *port, gcl_bool on) { return GclWinEngineMaster(port, on); }
u64  gcl_engine_time(void) { return GclWinEngineTime(); }
void gcl_engine_wait(u32 us) { GclWinEngineWait(us); }
int  gcl_live_platform(void *port, u64 *out) { return GclWinLivePlatform(port, out); }
int  gcl_live_launch(void *port, u32 lo, u32 hi) { return GclWinLiveLaunch(port, lo, hi); }
void gcl_live_sync(void *port, u32 op) { GclWinLiveSync(port, op); }
void gcl_seq_trace(void *port, u32 index, u32 op, u32 addr) { GclWinSeqTrace(port, index, op, addr); }
int  gcl_seq_core(void *port, u32 op) { return GclWinSeqCore(port, op); }
u32  gcl_seq_reg(void *port, u32 addr) { return GclWinSeqReg(port, addr); }
int  gcl_seq_put(void *port, u32 addr, u32 value) { return GclWinSeqPut(port, addr, value); }
int  gcl_vm_root(void *port, u64 *out) { return GclWinVmRoot(port, out); }
void gcl_vm_record(void *port, const u32 *words) { GclWinVmRecord(port, words); }
int  gcl_pramin_open(void *port, u64 a, u64 b, u32 write, u32 methods) { return GclWinPraminOpen(port, a, b, write, methods); }
int  gcl_pramin_io(void *port, u32 op, u32 slot, u8 *buf) { return GclWinPraminIo(port, op, slot, buf); }
int  gcl_gr_prepare(void *port, u64 pa, u64 bytes, const u32 *sizes, u32 mapped) { return GclWinGrPrepare(port, pa, bytes, sizes, mapped); }
int  gcl_gr_restore(void *port) { return GclWinGrRestore(port); }
int  gcl_gr_event(void *port, u32 phase, u32 runlist) { return GclWinGrEvent(port, phase, runlist); }
int  gcl_ce_data(void *port, u64 pa, u32 pages) { return GclWinCeData(port, pa, pages); }
int  gcl_ce_ready(void *port, u64 *method) { return GclWinCeReady(port, method); }
int  gcl_ce_run(void *port, u32 runlist, u32 jobs, u32 depth) { return GclWinCeRun(port, runlist, jobs, depth); }
int  gcl_ce_restore(void *port) { return GclWinCeRestore(port); }
int  gcl_rm_take(void *port, u32 *cmd, u8 **buf, u32 *len) { return GclWinRmTake(port, cmd, buf, len); }
void gcl_rm_done(void *port, s32 rc, u32 nv_status, u32 out_len) { GclWinRmDone(port, rc, nv_status, out_len); }

/* Temporary stubs until driver.c implements them */
#ifdef GCL_STUB_CALLBACKS
u32  GclWinEngineRead(void *p, u32 r) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(r); return 0xFFFFFFFFu; }
void GclWinEngineWrite(void *p, u32 r, u32 v) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(r); UNREFERENCED_PARAMETER(v); }
int  GclWinEngineMaster(void *p, gcl_bool on) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(on); return -19; }
u64  GclWinEngineTime(void) { return 0; }
void GclWinEngineWait(u32 us) { UNREFERENCED_PARAMETER(us); }
int  GclWinLivePlatform(void *p, u64 *o) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(o); return -19; }
int  GclWinLiveLaunch(void *p, u32 l, u32 h) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(l); UNREFERENCED_PARAMETER(h); return -19; }
void GclWinLiveSync(void *p, u32 o) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(o); }
void GclWinSeqTrace(void *p, u32 i, u32 o, u32 a) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(i); UNREFERENCED_PARAMETER(o); UNREFERENCED_PARAMETER(a); }
int  GclWinSeqCore(void *p, u32 o) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(o); return -19; }
u32  GclWinSeqReg(void *p, u32 a) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(a); return 0; }
int  GclWinSeqPut(void *p, u32 a, u32 v) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(a); UNREFERENCED_PARAMETER(v); return -19; }
int  GclWinVmRoot(void *p, u64 *o) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(o); return -19; }
void GclWinVmRecord(void *p, const u32 *w) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(w); }
int  GclWinPraminOpen(void *p, u64 a, u64 b, u32 w, u32 m) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(a); UNREFERENCED_PARAMETER(b); UNREFERENCED_PARAMETER(w); UNREFERENCED_PARAMETER(m); return -19; }
int  GclWinPraminIo(void *p, u32 o, u32 s, u8 *b) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(o); UNREFERENCED_PARAMETER(s); UNREFERENCED_PARAMETER(b); return -19; }
int  GclWinGrPrepare(void *p, u64 pa, u64 b, const u32 *sz, u32 m) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(pa); UNREFERENCED_PARAMETER(b); UNREFERENCED_PARAMETER(sz); UNREFERENCED_PARAMETER(m); return -19; }
int  GclWinGrRestore(void *p) { UNREFERENCED_PARAMETER(p); return -19; }
int  GclWinGrEvent(void *p, u32 ph, u32 rl) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(ph); UNREFERENCED_PARAMETER(rl); return -19; }
int  GclWinCeData(void *p, u64 pa, u32 pg) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(pa); UNREFERENCED_PARAMETER(pg); return -19; }
int  GclWinCeReady(void *p, u64 *m) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(m); return -19; }
int  GclWinCeRun(void *p, u32 rl, u32 j, u32 d) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(rl); UNREFERENCED_PARAMETER(j); UNREFERENCED_PARAMETER(d); return -19; }
int  GclWinCeRestore(void *p) { UNREFERENCED_PARAMETER(p); return -19; }
int  GclWinRmTake(void *p, u32 *c, u8 **b, u32 *l) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(c); UNREFERENCED_PARAMETER(b); UNREFERENCED_PARAMETER(l); return 0; }
void GclWinRmDone(void *p, s32 r, u32 s, u32 o) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(r); UNREFERENCED_PARAMETER(s); UNREFERENCED_PARAMETER(o); }
#endif
