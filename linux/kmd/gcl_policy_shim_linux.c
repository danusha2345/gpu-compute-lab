/* Linux kernel shim forwarding Rust gcl_policy.o FFI callbacks to gcl_hw.c */
#include <linux/types.h>

typedef u8 gcl_bool;

extern u32  GclWinEngineRead(void *port, u32 reg);
extern void GclWinEngineWrite(void *port, u32 reg, u32 value);
extern int  GclWinEngineMaster(void *port, gcl_bool on);
extern u64  GclWinEngineTime(void);
extern void GclWinEngineWait(u32 us);
extern int  GclWinLivePlatform(void *port, u64 *out);
extern int  GclWinLiveLaunch(void *port, u32 lo, u32 hi);
extern void GclWinLiveSync(void *port, u32 op);
extern void GclWinSeqTrace(void *port, u32 index, u32 op, u32 addr);
extern int  GclWinSeqCore(void *port, u32 op);
extern u32  GclWinSeqReg(void *port, u32 addr);
extern int  GclWinSeqPut(void *port, u32 addr, u32 value);
extern int  GclWinVmRoot(void *port, u64 *out);
extern void GclWinVmRecord(void *port, const u32 *words);
extern int  GclWinPraminOpen(void *port, u64 a, u64 b, u32 write, u32 methods);
extern int  GclWinPraminIo(void *port, u32 op, u32 slot, u8 *buf);
extern int  GclWinGrPrepare(void *port, u64 pa, u64 bytes, const u32 *sizes, u32 mapped);
extern int  GclWinGrRestore(void *port);
extern int  GclWinGrEvent(void *port, u32 phase, u32 runlist);
extern int  GclWinCeData(void *port, u64 pa, u32 pages);
extern int  GclWinCeReady(void *port, u64 *method);
extern int  GclWinCeRun(void *port, u32 runlist, u32 jobs, u32 depth);
extern int  GclWinCeRestore(void *port);
extern int  GclWinRmTake(void *port, u32 *cmd, u8 **buf, u32 *len);
extern void GclWinRmDone(void *port, s32 rc, u32 nv_status, u32 out_len);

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
