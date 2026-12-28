#include "gcl_hw.h"
#include "gcl_copy_sass.h"
#include "gcl_copy2d_sass.h"

typedef UINT8  u8;
typedef UINT32 u32;
typedef UINT64 u64;

/* External Rust policy entry points in gcl_policy.obj */
extern int  gcl_ga102_rom(const u8 *rom, size_t len, u32 board_id, u32 *out);
extern int  gcl_fwsec_info(const u8 *rom, size_t len, u32 board_id, u32 *meta);
extern int  gcl_ga102_sec2_prepare(u32 kind, const u8 *fw, size_t len, u32 rev, u8 *out, size_t out_len, u32 *desc);
extern int  gcl_fwsec_images(const u8 *rom, size_t len, u32 board_id, const u64 *meta64, u32 rev, u8 *out, size_t out_len, u32 *meta, u32 build);
extern int  gcl_fwsec_plan(const u32 *rom, const u64 *meta64, u32 *fwsec, u32 check);
extern size_t gcl_ga10x_radix(const u8 *img, size_t len, GCL_RADIX_WORKSPACE *ws, size_t ws_len, u64 mask);
C_ASSERT(sizeof(GCL_VRAM_SPAN) == 24);
C_ASSERT(FIELD_OFFSET(GCL_VRAM_SPAN, Used) == 16);
C_ASSERT(sizeof(GCL_VA_SPAN) == 12);
C_ASSERT(FIELD_OFFSET(GCL_VA_SPAN, Used) == 8);
C_ASSERT(sizeof(GCL6_D2D_ITEM) == 24);
extern u8   gcl_rs_span_alloc(GCL_VRAM_SPAN *spans, u32 max_spans, u64 need_pages, u64 align_2m_threshold, u8 allow_unaligned_fallback, u64 *out_start_page);
extern u8   gcl_rs_span_alloc_top(GCL_VRAM_SPAN *spans, u32 max_spans, u64 need_pages, u64 *out_start_page);
extern u8   gcl_rs_vram_alloc_plan(GCL_VRAM_SPAN *spans, u32 max_spans, u64 need_pages, u64 bar1_mapped_base_pa, u64 bar1_mapped_bytes, u8 prefer_bar1, u8 bar1_active, u8 is_vmm, u8 multi_gpu, u64 *out_start_page);
extern void gcl_rs_span_return_coalesced(GCL_VRAM_SPAN *spans, u32 max_spans, u64 start_page, u64 page_count);
extern u64  gcl_rs_span_total_free_pages(const GCL_VRAM_SPAN *spans, u32 max_spans);
extern u8   gcl_rs_va_span_alloc(GCL_VA_SPAN *spans, u32 max_spans, u32 need_pages, ULONG *out_start_page);
extern void gcl_rs_va_span_return_coalesced(GCL_VA_SPAN *spans, u32 max_spans, u32 start_page, u32 page_count);
extern void gcl_rs_qmd_apply_prefetch(u32 *qmd, u32 qmd_words, u64 code_va, u32 code_bytes);
extern u32  gcl_rs_qmd_calc_smem_target_cfg(u32 boot0, u32 smem_aligned, u32 regs, u32 bx, u32 by, u32 bz, u32 carve_hint);
extern u32  gcl_rs_qmd_smem_cfg_for_bytes(u32 bytes);
extern u32  gcl_rs_qmd_max_smem_for_boot0(u32 boot0);
extern u32  gcl_rs_qmd_sass_ver_for_boot0(u32 boot0);
extern u32  gcl_rs_qmd_lmem_high_size(u32 lmem_bytes);
extern u32  gcl_rs_qmd_unpack_regs(u32 packed, u32 *out_barriers, u32 *out_carve_hint);
typedef struct _GCL_RS_QMD_SPEC {
    u32 block[3];
    u32 grid[3];
    u32 shared_bytes;
    u32 regs_packed;
    u32 lmem_bytes;
    u32 boot0;
    u64 cb0_va;
    u32 cb0_size;
    u32 qmd5;
    u64 code_va;
    u32 code_bytes;
    u32 is_last_batch;
    u32 dep_cnt;
    u32 dep_action;
    u64 next_qmd_va;
    u64 sem_va;
    u32 sem_val;
    u32 sem_release_wfi;
    u64 cb2_va;
    u32 cb2_bytes;
    u32 cb2_inv;
    u64 cb3_va;
    u32 cb3_bytes;
    u32 cb3_inv;
    u64 cb4_va;
    u32 cb4_bytes;
    u32 cb4_inv;
    u32 pad;
} GCL_RS_QMD_SPEC;
C_ASSERT(sizeof(GCL_RS_QMD_SPEC) == 160);
typedef struct _GCL_RS_GRAPH_NODE_INPUT {
    u32 block[3];
    u32 grid[3];
    u32 shared_bytes;
    u32 regs_packed;
    u32 lmem_bytes;
    u32 boot0;
    u64 cb0_va;
    u32 cb0_size;
    u32 node_idx;
    u64 code_va;
    u32 code_bytes;
    u32 is_dag;
    u64 first_rep2;
    u64 rep3;
    u64 base_va;
    u64 dag_sem_base;
    u32 wave_idx;
    u32 cb2_bytes;
    u64 cb2_va;
    u64 cb3_va;
    u32 cb3_bytes;
    u32 fallback_cb3_bytes;
    u64 fallback_cb3_va;
    u64 cb4_va;
    u32 cb4_bytes;
    u32 fallback_cb4_bytes;
    u64 fallback_cb4_va;
} GCL_RS_GRAPH_NODE_INPUT;
C_ASSERT(sizeof(GCL_RS_GRAPH_NODE_INPUT) == 168);
extern u32  gcl_rs_graph_layout_nodes(const ULONG *param_bytes, u32 count, ULONG *out_cb_off, ULONG *out_cb_size, ULONG *out_qmd_off, ULONG *out_total_bytes);
extern u32  gcl_rs_graph_build_node_spec(const GCL_RS_GRAPH_NODE_INPUT *input, const ULONG *node_qmd_off, u32 count, GCL_RS_QMD_SPEC *out_spec);
extern u32  gcl_rs_cb0_fill_header(u32 *cb, u32 cb_words, const ULONG *block, const ULONG *grid, u64 va_cb);
extern u32  gcl_rs_qmd_build_node(u32 *qmd, u32 qmd_words, const GCL_RS_QMD_SPEC *spec);
extern u32  gcl_rs_qmd_patch_fast(u32 *cb, u32 cb_words, u32 *qmd, u32 qmd_words, const ULONG *block, const ULONG *grid, u64 va_cb, u32 boot0, u32 regs_packed, u32 cb3_bytes, u32 cb4_bytes, u32 tag);
extern u32  gcl_rs_dag_scan_header(const u64 *rep3, u32 count, u32 emit_state, u32 has_lmem, u32 has_tex, u32 tex_gen, u32 max_chunk_bytes, ULONG *out_used_sem_mask, ULONG *out_push_words, ULONG *out_push_bytes);
extern u32  gcl_rs_dag_emit_pushbuf(u32 *out, u32 out_cap_words, const u64 *rep3, const ULONG *node_qmd_off, u32 count, u64 base_va, u64 dag_sem_base, u32 used_sem_mask, u32 emit_state, u32 compute_class, u64 lmem_va, u64 lmem_per_tpc, u32 has_tex, u32 tex_gen, u64 tsc_va, u64 tic_va, ULONG *out_lmem_patch_off);
extern u32  gcl_rs_pb_emit_sem_execute(u32 *out, u32 cap, u64 va, u32 payload, u32 flags);
extern u32  gcl_rs_pb_patch_dag_lmem(u32 *pb, u32 push_words, u32 patch_off, u64 lmem_va, u64 lmem_per_tpc);
extern u32  gcl_rs_graph_find_space(const ULONG *bits, u32 bit_words, u32 arena_bytes, u32 used_bytes, u32 hint, u32 bytes, ULONG *out_off);
extern void gcl_rs_graph_commit_space(ULONG *bits, u32 bit_words, u32 arena_bytes, ULONG *used_bytes, ULONG *hint, u32 off, u32 bytes);
extern void gcl_rs_graph_free_space(ULONG *bits, u32 bit_words, ULONG *used_bytes, ULONG *hint, u32 off, u32 bytes);
extern void gcl_rs_hw_decode_telemetry(u32 raw_tsens, u32 raw_t0, u32 pwm_div, u32 pwm_act, u32 raw_gpc_pll, u32 raw_mpll, u32 raw_pgraph, u32 pending, u32 boost_word, u32 vm_word44, u64 *out6);
typedef struct _GCL_RS_UM_STATE_PACK_IN {
    u64 local_mem_va;
    u64 local_mem_per_tpc;
    u64 copy_ext_va;
    u64 tex_pool_pa;
    u64 channel_state_lmem_va;
    u64 channel_state_lmem_tpc;
    u32 next_tag;
    u32 put;
    u32 last_window;
    u32 tlb_dirty;
    u32 data_dirty;
    u32 next_bank;
    u32 bank_tag_0;
    u32 bank_tag_1;
    u32 pending_tag;
    u32 cb3_bytes;
    u32 cb4_bytes;
    u32 ce_ready;
    u32 ce_disabled;
    u32 local_mem_per_thread;
    u32 ce2_pending_tag;
    u32 ce2_synced_on_gr_tag;
    u32 ce2_ready;
    u32 ce2_disabled;
    u32 ce2_runlist;
    u32 compute_class;
    u32 copy_code_ready;
    u32 copy_regs;
    u32 tex_pool_gen;
    u32 nvdec_ready;
    u32 nvdec_runlist;
    u32 nvdec_class;
    u32 nvdec_db;
    u32 nvenc_ready;
    u32 nvenc_runlist;
    u32 nvenc_class;
    u32 nvenc_db;
    u32 boot0;
    u32 channel_state_init;
    u32 channel_state_tex_gen;
    u32 last_release_wfi;
    u32 pad;
} GCL_RS_UM_STATE_PACK_IN;
C_ASSERT(sizeof(GCL_RS_UM_STATE_PACK_IN) == 192);

typedef struct _GCL_RS_UM_STATE_SYNC {
    u32 next_tag;
    u32 put;
    u32 next_bank;
    u32 bank_tag_0;
    u32 bank_tag_1;
    u32 pending_tag;
    u32 ce2_synced_on_gr_tag;
    u32 data_dirty;
    u32 channel_state_valid;
    u32 last_release_wfi;
    u32 invalidate_caches;
    u32 pad;
} GCL_RS_UM_STATE_SYNC;
C_ASSERT(sizeof(GCL_RS_UM_STATE_SYNC) == 48);

extern u32  gcl_rs_um_state_pack(const GCL_RS_UM_STATE_PACK_IN *input, u32 *out_words);
extern u32  gcl_rs_um_state_reconcile(const u32 *words, GCL_RS_UM_STATE_SYNC *km);
extern u32  gcl_hw_compute_class_for_boot0(u32 boot0);
extern u32  gcl_hw_copy_class_for_boot0(u32 boot0);
extern u32  gcl_hw_slm_pool_layout(u32 boot0, u32 per_thread, u32 min_per_thread, u32 hw_tpcs, u64 *out_per_tpc, u64 *out_total_bytes);
extern u64  gcl_mmu_pte_sys(u64 pa);
extern u64  gcl_mmu_pte_sys_cached(u64 pa);
extern u64  gcl_mmu_pte_vid(u64 pa);
extern u64  gcl_mmu_pde_sys(u64 pa);
extern u64  gcl_mmu_pde_vid(u64 pa);
extern u64  gcl_mmu_bar1_pte_vid(u64 pa);
extern u64  gcl_bar1_rebind_check(u32 block_reg, u64 fb_len);
extern u32  gcl_bar1_is_ampere(u32 boot0);
extern u32  gcl_bar1_inv_cmd(u32 boot0);
extern u32  gcl_bar1_plan(u64 bar1_len, u64 vram_bytes, u64 vram_free_base, u64 vram_free_limit, u64 span_start_page, u64 span_pages, GCL_BAR1_PLAN *out);
extern u32  gcl_bar1_slide_base(u64 cur_base, u64 map_bytes, u64 vram_free_limit, u64 target_pa, u64 length, u64 *out_new_base);
extern u32  gcl_bar1_rebind_seq(u32 boot0, u32 block_reg, u64 fb_len, u64 root_pa, GCL_BAR1_REBIND_SEQ *out);
extern u64  gcl_bar1_pd0_slot_offset(u64 page_2m_index);
extern u32  gcl_bar1_build_tables(const GCL_BAR1_PLAN *plan, u64 *pd2_out, u64 *pd1_out, u64 *pd0_out, size_t pd0_cap_u64);
extern void gcl_mmu_fill_split_pt(u64 *pt, u64 leaf_pte);
extern u32  gcl_hw_graph_arena_chunks(u64 vram_bytes);
extern u32  gcl_hw_code_arena_chunks(u64 vram_bytes);
extern u64  gcl_hw_max_warps_per_sm(u32 boot0);
extern u32  gcl_hw_emit_channel_state(u32 *out, size_t cap, u32 compute_class, u64 lmem_va, u64 lmem_per_tpc, u32 has_tex_pool, u64 tsc_va, u64 tic_va);
extern u32  gcl_hw_emit_compute_push(u32 *out, size_t cap, u32 need_ce2_acq, u64 va_ce2_sem, u32 ce2_tag, u32 need_state, u32 compute_class, u64 lmem_va, u64 lmem_per_tpc, u32 has_tex_pool, u64 tsc_va, u64 tic_va, u64 va_qmd);
extern u32  gcl_hw_emit_ce_linear(u32 *out, size_t cap, u32 copy_class, u64 src_va, u64 dst_va, u64 total_bytes, u64 start_done, u32 max_words, u64 va_sem, u32 tag, u32 emit_gr_wfi, u64 *out_done);
extern u32  gcl_hw_emit_ce_copy2d(u32 *out, size_t cap, u32 copy_class, u64 src_va, u64 dst_va, u32 src_pitch, u32 dst_pitch, u32 width, u32 height, u64 va_sem, u32 tag);
extern u32  gcl_hw_emit_ce_batch(u32 *out, size_t cap, u32 copy_class, const GCL6_D2D_ITEM *items, u32 count, u32 start_idx, u32 max_words, u64 va_sem, u32 tag, u32 *out_next_idx);
extern u64  gcl_ga10x_wpr(const GCL_RADIX_WORKSPACE *ws, GCL_WPR_REQUEST *req, const u8 *loader, size_t loader_len);
extern int  gcl_gsp_init(u8 *lib, size_t len, u64 dma, u64 mask);
extern int  gcl_gsp_host_prefix(u8 *lib, size_t len, u64 dma, u64 mask, const u64 *params, u8 *tmp, size_t tmp_len, u64 fb, u64 first, u32 check);
extern u32  gcl_ga102_bounds(u32 mib, u32 fuse, u32 vga, u64 *out);
extern int  gcl_ga102_falcon(void *port, u32 boot0, const u32 *meta, u64 dma, u32 step, u32 *stats);
extern int  gcl_gsp_live(void *port, u8 *lib, size_t len, const u64 *args, u8 *work, size_t work_len, u32 *rpc);
extern int  gcl_ga102_booter(void *port, u32 boot0, const u32 *meta, const u32 (*desc)[8], const u64 *dma, u32 action, u32 *out);
extern int  gcl_ga102_seq_core(void *port, u32 op, u32 boot0, u64 lib_dma, u32 loader_ver);
extern int  gcl_gr_tables(u8 *gr_cpu, size_t gr_len, u64 gr_dma, u64 pa, const u32 *sizes, u32 mode);
extern int  gcl_gr_pdb(u64 *staging, size_t len, u64 pd, u64 pa, const u32 *sizes);
extern int  gcl_gr_tlb_plan(u64 dma, size_t len, u64 *plan);

static __inline u32 MmioR32(_In_ const GCL_HW_CTX *Hw, _In_ u32 Off)
{
    return READ_REGISTER_ULONG((volatile ULONG *)(Hw->Bar0 + Off));
}

static __inline VOID MmioW32(_In_ const GCL_HW_CTX *Hw, _In_ u32 Off, _In_ u32 Val)
{
    WRITE_REGISTER_ULONG((volatile ULONG *)(Hw->Bar0 + Off), Val);
}

static BOOLEAN GclAllocDma(_In_ GCL_HW_CTX *Hw, _In_ SIZE_T Bytes, _Out_ GCL_DMA_BUF *Out)
{
    NTSTATUS st;
    PHYSICAL_ADDRESS la;
    RtlZeroMemory(Out, sizeof(*Out));
    st = WdfCommonBufferCreate(Hw->DmaEnabler, Bytes, WDF_NO_OBJECT_ATTRIBUTES, &Out->Handle);
    if (!NT_SUCCESS(st)) return FALSE;
    Out->Cpu = (PUCHAR)WdfCommonBufferGetAlignedVirtualAddress(Out->Handle);
    la = WdfCommonBufferGetAlignedLogicalAddress(Out->Handle);
    Out->Pa = (ULONGLONG)la.QuadPart;
    Out->Bytes = Bytes;
    RtlZeroMemory(Out->Cpu, Bytes);
    return TRUE;
}

static VOID GclFreeDma(_Inout_ GCL_DMA_BUF *Buf)
{
    if (Buf->Handle) {
        WdfObjectDelete(Buf->Handle);
    }
    RtlZeroMemory(Buf, sizeof(*Buf));
}

static BOOLEAN GclLoadFile(_In_ PCWSTR NtPath, _Out_ PUCHAR *DataOut, _Out_ SIZE_T *LenOut)
{
    UNICODE_STRING us;
    OBJECT_ATTRIBUTES oa;
    IO_STATUS_BLOCK iosb;
    FILE_STANDARD_INFORMATION fsi;
    HANDLE h = NULL;
    NTSTATUS st;
    PUCHAR buf = NULL;
    SIZE_T len;

    *DataOut = NULL;
    *LenOut = 0;
    RtlInitUnicodeString(&us, NtPath);
    InitializeObjectAttributes(&oa, &us, OBJ_CASE_INSENSITIVE | OBJ_KERNEL_HANDLE, NULL, NULL);
    st = ZwCreateFile(&h, GENERIC_READ, &oa, &iosb, NULL, FILE_ATTRIBUTE_NORMAL,
                      FILE_SHARE_READ, FILE_OPEN, FILE_SYNCHRONOUS_IO_NONALERT, NULL, 0);
    if (!NT_SUCCESS(st)) return FALSE;

    st = ZwQueryInformationFile(h, &iosb, &fsi, sizeof(fsi), FileStandardInformation);
    if (!NT_SUCCESS(st) || fsi.EndOfFile.QuadPart <= 0 || fsi.EndOfFile.QuadPart > (64LL * 1024LL * 1024LL)) {
        ZwClose(h);
        return FALSE;
    }
    len = (SIZE_T)fsi.EndOfFile.QuadPart;
    buf = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, len, 'wFlG');
    if (!buf) {
        ZwClose(h);
        return FALSE;
    }
    st = ZwReadFile(h, NULL, NULL, NULL, &iosb, buf, (ULONG)len, NULL, NULL);
    ZwClose(h);
    if (!NT_SUCCESS(st) || iosb.Information != len) {
        ExFreePoolWithTag(buf, 'wFlG');
        return FALSE;
    }
    *DataOut = buf;
    *LenOut = len;
    return TRUE;
}

static VOID GclPciFlr(_In_ GCL_HW_CTX *Hw)
{
    u32 cfg[16] = {0};
    u8 cap = 0, next = 0;
    USHORT status = 0, devctl = 0;
    u32 i;
    LARGE_INTEGER dt;

    if (!Hw->HasBusIf) return;
    Hw->BusIf.GetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, &status, 6, sizeof(status));
    if (!(status & 0x0010U)) return;
    Hw->BusIf.GetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, &cap, 0x34, 1);
    cap &= 0xFCU;
    for (i = 0; i < 48U && cap >= 0x40U; i++) {
        u8 hdr[2] = {0, 0};
        Hw->BusIf.GetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, hdr, cap, 2);
        if (hdr[0] == 0x10U) break;
        next = hdr[1] & 0xFCU;
        if (next == cap) { cap = 0; break; }
        cap = next;
    }
    if (cap < 0x40U) return;

    for (i = 0; i < 16U; i++) {
        Hw->BusIf.GetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, &cfg[i], i * 4U, 4);
    }
    Hw->BusIf.GetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, &devctl, cap + 8U, sizeof(devctl));
    devctl |= 0x8000U;
    Hw->BusIf.SetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, &devctl, cap + 8U, sizeof(devctl));

    dt.QuadPart = -2500000LL; /* 250 ms */
    KeDelayExecutionThread(KernelMode, FALSE, &dt);

    for (i = 4U; i <= 9U; i++) {
        Hw->BusIf.SetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, &cfg[i], i * 4U, 4);
    }
    Hw->BusIf.SetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, &cfg[15], 15U * 4U, 4);
    Hw->BusIf.SetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, &cfg[1], 4U, 4);

    for (i = 0; i < 40U; i++) {
        u32 b0 = MmioR32(Hw, 0x0);
        u32 mb = MmioR32(Hw, 0x1183a4U);
        if (b0 == Hw->Boot0 && (mb >> 20) != 0xbadU && mb != 0) break;
        dt.QuadPart = -250000LL; /* 25 ms */
        KeDelayExecutionThread(KernelMode, FALSE, &dt);
    }
}

static BOOLEAN GclPraminValid(_In_ u32 V)
{
    return V != 0xFFFFFFFFu && ((V >> 20) != 0xbadU);
}

static int GclPraminFlush(_In_ GCL_HW_CTX *Hw)
{
    u32 val, polls = 0;

    KeMemoryBarrier();
    MmioW32(Hw, GCL_PFLUSH, 1);
    val = MmioR32(Hw, GCL_PFLUSH);
    if (!GclPraminValid(val)) return -5;
    if (!(val & 2U)) return 0;

    {
        u64 freq = Hw->QpcFreq ? (u64)Hw->QpcFreq : 10000000ULL;
        u64 deadline = (u64)KeQueryPerformanceCounter(NULL).QuadPart + (freq * 2ULL);
        do {
            val = MmioR32(Hw, GCL_PFLUSH);
            if (!GclPraminValid(val)) return -5;
            if (!(val & 2U)) return 0;
            if (polls++ < 16) YieldProcessor();
            else KeStallExecutionProcessor(1);
        } while ((u64)KeQueryPerformanceCounter(NULL).QuadPart < deadline);
    }
    return -110;
}

static u64 GclMakePteSys(_In_ u64 Pa) { return gcl_mmu_pte_sys(Pa); }
static u64 GclMakePteSysCached(_In_ u64 Pa) { return gcl_mmu_pte_sys_cached(Pa); }
static u64 GclMakePteVid(_In_ u64 Pa) { return gcl_mmu_pte_vid(Pa); }
static u64 GclMakePdeSys(_In_ u64 Pa) { return gcl_mmu_pde_sys(Pa); }

static NTSTATUS GclLaunchCopyKernel(_Inout_ GCL_HW_CTX *Hw, _In_ const GCL6_LAUNCH_EX *CopyEx);
static VOID GclSyncFromUmState(_Inout_ GCL_HW_CTX *Hw);
static VOID GclPublishUmState(_Inout_ GCL_HW_CTX *Hw);
static ULONG GclGraphArenaChunksForVram(ULONGLONG vramBytes)
{
    return (ULONG)gcl_hw_graph_arena_chunks(vramBytes);
}
static ULONG GclCodeArenaChunksForVram(ULONGLONG vramBytes)
{
    ULONG chunks = (ULONG)gcl_hw_code_arena_chunks(vramBytes);
    if (chunks > GCL_CODE_ARENA_CHUNKS) {
        chunks = GCL_CODE_ARENA_CHUNKS;
    }
    return chunks;
}
static __inline BOOLEAN GclIsAmpereSm86(_In_ u32 Boot0)
{
    return gcl_bar1_is_ampere(Boot0) ? TRUE : FALSE;
}
static VOID GclTlbInvalidate(_In_ GCL_HW_CTX *Hw)
{
    /* GA102 VFN invalidate: one PDB, all VAs (matches ce_tlb.rs::sys_invalidate).
     * Do NOT pass GCL_GR_IMAGE (14 pages) to gcl_gr_tlb_plan which requires 43 pages. */
    u64 dma = Hw->ImageBuf.Pa;
    u64 number = dma >> 12;
    u32 lo = (u32)(((number & 0x0fffffffULL) << 4) | 2ULL);
    u32 hi = (u32)(number >> 28);
    u32 cmd = 0x80000001U;
    u32 i;
    if (!dma || (dma & (GCL_PG - 1ULL))) {
        return;
    }
    /* Bit 31 (0x80000000) is TRIGGER (self-clearing when HW completes);
     * Bit 0 (1U) is ALL_VA (stays 1!). Previously polling bit 0 spun all 100,000 PCIe reads (~94 ms)! */
    for (i = 0; i < 40000; i++) {
        if ((MmioR32(Hw, GCL_INV_CMD) & 0x80000000U) == 0) break;
        YieldProcessor();
    }
    KeMemoryBarrier();
    MmioW32(Hw, GCL_INV_PDB, lo);
    MmioW32(Hw, GCL_INV_UPPER, hi);
    MmioW32(Hw, GCL_INV_CMD, cmd);
    for (i = 0; i < 40000; i++) {
        if ((MmioR32(Hw, GCL_INV_CMD) & 0x80000000U) == 0) break;
        YieldProcessor();
    }
    KeMemoryBarrier();
}

static int GclInstallUserVaspace(_In_ GCL_HW_CTX *Hw)
{
    u64 va = 0x8040200000ULL; /* WINDOW */
    u32 p0 = (u32)(va >> 47);
    u32 p1 = (u32)((va >> 38) & 511ULL);
    u32 p2 = (u32)((va >> 29) & 511ULL);
    u64 *pde3 = (u64 *)(Hw->ImageBuf.Cpu + 0U * GCL_PG);
    u64 *pde2 = (u64 *)(Hw->ImageBuf.Cpu + 1U * GCL_PG);
    u64 *pde1 = (u64 *)(Hw->ImageBuf.Cpu + 2U * GCL_PG);
    u64 *pde0 = (u64 *)(Hw->ImageBuf.Cpu + 3U * GCL_PG);
    u64 *ptw  = (u64 *)(Hw->ImageBuf.Cpu + 4U * GCL_PG);
    u64 *pt0  = (u64 *)Hw->UserPts[0].Cpu;
    u32 i;

    RtlZeroMemory(Hw->ImageBuf.Cpu, GCL_GR_IMAGE);
    pde3[p0] = GclMakePdeSys(Hw->ImageBuf.Pa + 1ULL * GCL_PG);
    pde2[p1] = GclMakePdeSys(Hw->ImageBuf.Pa + 2ULL * GCL_PG);
    pde1[p2] = GclMakePdeSys(Hw->ImageBuf.Pa + 3ULL * GCL_PG);
    /* Link GR context tables (GCL_GR_TABLES) at 0x80_6000_0000 */
    pde1[(u32)((0x8060000000ULL >> 29) & 511ULL)] = GclMakePdeSys(Hw->GrBuf.Pa);

    /* WINDOW (0x8040200000): slot 1 -> GR0 GPFIFO ring, slot 2 -> Dedicated Async LCE (Ce2) GPFIFO ring */
    pde0[1U * 2U + 1U] = GclMakePdeSys(Hw->ImageBuf.Pa + 4ULL * GCL_PG);
    ptw[1] = GclMakePteSys(Hw->ImageBuf.Pa + 5ULL * GCL_PG);
    if (Hw->Ce2RingBuf.Pa) {
        ptw[2] = GclMakePteSys(Hw->Ce2RingBuf.Pa);
    }
    if (Hw->NvdecRingBuf.Pa) {
        ptw[3] = GclMakePteSys(Hw->NvdecRingBuf.Pa);
    }
    if (Hw->NvencRingBuf.Pa) {
        ptw[4] = GclMakePteSys(Hw->NvencRingBuf.Pa);
    }

    /* Install PT[0] (PT[1..253] allocated lazily on demand in GclHwMapPages) */
    pde0[2U * 2U + 1U] = GclMakePdeSys(Hw->UserPts[0].Pa);

    /* Map static control pages in PT[0]:
     *   12       : Release semaphore
     *   16..143  : CB0 batch ring (64 x 8 KiB = full 4096B CUDA param bank)
     *   144..207 : QMDV03_00 batch ring (64 x 4 KiB)
     *   208..271 : Pushbuffer batch ring (64 x 4 KiB)
     * Map extended control pages at GCL_CTRL_EXT_VA_BASE (PDE1[508]):
     *   PT[0..1] : Kernel code (4 MiB = 1024 x 4 KiB)
     *   PT[2]    : CB2 (64 KiB) + CB3 (64 KiB) */
    pt0[12] = GclMakePteSys(Hw->KernelSemBuf.Pa);
    for (i = 0; i < GCL_BATCH_SLOTS; i++) {
        pt0[16U  + i * 2U]      = GclMakePteSys(Hw->KernelCbBuf.Pa + (u64)(i * 2U) * GCL_PG);
        pt0[16U  + i * 2U + 1U] = GclMakePteSys(Hw->KernelCbBuf.Pa + (u64)(i * 2U + 1U) * GCL_PG);
        pt0[144U + i]           = GclMakePteSys(Hw->KernelQmdBuf.Pa  + (u64)i * GCL_PG);
        pt0[208U + i]           = GclMakePteSys(Hw->KernelPushBuf.Pa + (u64)i * GCL_PG);
    }
    {
        u64 *epde0 = (u64 *)Hw->CtrlExtPde0.Cpu;
        u64 *ept0  = (u64 *)Hw->CtrlExtPts[0].Cpu;
        u64 *ept1  = (u64 *)Hw->CtrlExtPts[1].Cpu;
        u64 *ept2  = (u64 *)Hw->CtrlExtPts[2].Cpu;
        pde1[GCL_CTRL_EXT_PDE1] = GclMakePdeSys(Hw->CtrlExtPde0.Pa);
        epde0[0U * 2U + 1U] = GclMakePdeSys(Hw->CtrlExtPts[0].Pa);
        epde0[1U * 2U + 1U] = GclMakePdeSys(Hw->CtrlExtPts[1].Pa);
        epde0[2U * 2U + 1U] = GclMakePdeSys(Hw->CtrlExtPts[2].Pa);
        for (i = 0; i < 512U; i++) {
            ept0[i] = GclMakePteSys(Hw->KernelCodeBuf.Pa + (u64)i * GCL_PG);
            ept1[i] = GclMakePteSys(Hw->KernelCodeBuf.Pa + (u64)(512U + i) * GCL_PG);
        }
        for (i = 0; i < GCL_CB2_PAGES; i++) {
            ept2[i] = GclMakePteSys(Hw->KernelCb2Buf.Pa + (u64)i * GCL_PG);
        }
        for (i = 0; i < GCL_CB3_PAGES; i++) {
            ept2[16U + i] = GclMakePteSys(Hw->KernelCb3Buf.Pa + (u64)i * GCL_PG);
        }
        for (i = 0; i < GCL_CB4_PAGES; i++) {
            ept2[32U + i] = GclMakePteSys(Hw->KernelCb4Buf.Pa + (u64)i * GCL_PG);
        }
        if (Hw->TexPoolBuf.Pa) {
            for (i = 0; i < GCL_TEX_POOL_PAGES; i++) {
                ept2[64U + i] = GclMakePteSys(Hw->TexPoolBuf.Pa + (u64)i * GCL_PG);
            }
        }
        for (i = 0; i < GCL_CODE_ARENA_CHUNKS; i++) {
            if (Hw->CodeArenaBuf[i].Pa && Hw->CodeArenaPts[i].Cpu) {
                u64 *apt = (u64 *)Hw->CodeArenaPts[i].Cpu;
                ULONG p;
                epde0[(3U + i) * 2U + 1U] = GclMakePdeSys(Hw->CodeArenaPts[i].Pa);
                for (p = 0; p < 512U; p++) {
                    apt[p] = GclMakePteSys(Hw->CodeArenaBuf[i].Pa + (u64)p * GCL_PG);
                }
            }
        }
    }

    /* Install PT[1..8] for zero-copy MDL DMA window (16 MiB) */
    {
        ULONG p;
        for (p = 0; p < GCL_STAGING_PT_COUNT; p++) {
            ULONG ptIdx = GCL_STAGING_PT_START + p;
            pde0[(2U + ptIdx) * 2U + 1U] = GclMakePdeSys(Hw->UserPts[ptIdx].Pa);
        }
        Hw->StagingVa = GCL_STAGING_VA_BASE;
    }

    /* Initialize GDDR6X VRAM physical free-list dynamically from GPU bounds & WPR2 top */
    RtlZeroMemory(Hw->VramSpans, sizeof(Hw->VramSpans));
    Hw->VramReady = FALSE;
    Hw->CodeArenaVidPa = 0ULL;
    Hw->CodeArenaMaxChunks = GclCodeArenaChunksForVram(Hw->VramBytes);
    Hw->GraphArenaVidPa = 0ULL;
    Hw->GraphArenaChunks = 0U;
    Hw->GraphArenaBytes = 0U;
    if (Hw->First > (256ULL << 20)) {
        ULONGLONG align2m = (2ULL << 20);
        ULONGLONG base = (256ULL << 20);
        ULONGLONG grEnd = (Hw->GrPa + Hw->GrBytes + (64ULL << 20) + (align2m - 1ULL)) & ~(align2m - 1ULL);
        ULONGLONG limit = (Hw->First & ~(align2m - 1ULL)) - (64ULL << 20);
        ULONG cChunks = GclCodeArenaChunksForVram(Hw->VramBytes);
        const ULONGLONG arenaBytes = (ULONGLONG)cChunks * (ULONGLONG)GCL_CODE_ARENA_CHUNK_BYTES;
        const ULONGLONG cbConstBytes = (2ULL << 20); /* 2 MiB VRAM chunk for CB3 + CB4 */
        ULONG gChunks = GclGraphArenaChunksForVram(Hw->VramBytes);
        ULONGLONG graphBytes = (ULONGLONG)gChunks * (2ULL << 20); /* prebuilt QMD+CB0 */
        if (grEnd > base && grEnd < limit) base = grEnd;
        while (gChunks > 0U && limit <= base + arenaBytes + cbConstBytes + graphBytes + (16ULL << 20)) {
            gChunks = (gChunks > 32U) ? (gChunks - 32U) : 0U;
            graphBytes = (ULONGLONG)gChunks * (2ULL << 20);
        }
        if (gChunks > 0U && limit > base + arenaBytes + cbConstBytes + graphBytes + (16ULL << 20) && Hw->CtrlExtPde0.Cpu && Hw->CodeArenaStagePt.Cpu && Hw->CodeArenaBuf[0].Pa) {
            u64 *epde0 = (u64 *)Hw->CtrlExtPde0.Cpu;
            u64 *spt = (u64 *)Hw->CodeArenaStagePt.Cpu;
            u64 cbVidPa;
            ULONG ci, cp;
            Hw->CodeArenaVidPa = base;
            Hw->CodeArenaMaxChunks = cChunks;
            base += arenaBytes;
            cbVidPa = base;
            base += cbConstBytes;
            Hw->GraphArenaVidPa = base;
            Hw->GraphArenaChunks = gChunks;
            Hw->GraphArenaBytes = gChunks * (2U * 1024U * 1024U);
            base += graphBytes;
            Hw->GraphArenaHint = Hw->GraphArenaUsed = 0U;
            RtlZeroMemory(Hw->GraphArenaBits, sizeof(Hw->GraphArenaBits));
            epde0[GCL_CODE_ARENA_STAGE_PDE0 * 2U + 1U] = GclMakePdeSys(Hw->CodeArenaStagePt.Pa);
            for (cp = 0; cp < 512U; cp++) {
                spt[cp] = GclMakePteSys(Hw->CodeArenaBuf[0].Pa + (u64)cp * GCL_PG);
            }
            for (ci = 0; ci < Hw->CodeArenaMaxChunks; ci++) {
                u64 chunkPa = Hw->CodeArenaVidPa + (u64)ci * (u64)GCL_CODE_ARENA_CHUNK_BYTES;
                /* 2 MiB huge-page leaf directly in PDE0 (IS_PTE=1, zero 4K PT walks) */
                epde0[(GCL_CODE_ARENA_PDE0_BASE + ci) * 2U + 0U] = GclMakePteVid(chunkPa);
                epde0[(GCL_CODE_ARENA_PDE0_BASE + ci) * 2U + 1U] = 0ULL;
            }
            for (ci = 0; ci < Hw->GraphArenaChunks; ci++) {
                u64 chunkPa = Hw->GraphArenaVidPa + (u64)ci * (2ULL * 1024ULL * 1024ULL);
                /* 2 MiB huge-page leaf directly in PDE0 (IS_PTE=1, zero 4K PT walks) */
                epde0[(GCL_GRAPH_ARENA_PDE0_BASE + ci) * 2U + 0U] = GclMakePteVid(chunkPa);
                epde0[(GCL_GRAPH_ARENA_PDE0_BASE + ci) * 2U + 1U] = 0ULL;
            }
            if (Hw->CtrlExtPts[2].Cpu) {
                u64 *ept2 = (u64 *)Hw->CtrlExtPts[2].Cpu;
                for (cp = 0; cp < GCL_CB3_PAGES; cp++) {
                    ept2[16U + cp] = GclMakePteVid(cbVidPa + (u64)cp * GCL_PG);
                }
                for (cp = 0; cp < GCL_CB4_PAGES; cp++) {
                    ept2[32U + cp] = GclMakePteVid(cbVidPa + (u64)(GCL_CB3_MAX_BYTES) + (u64)cp * GCL_PG);
                }
                for (cp = 0; cp < 16U; cp++) {
                    ept2[48U + cp] = GclMakePteVid(cbVidPa + (u64)(GCL_CB3_MAX_BYTES + GCL_CB4_MAX_BYTES) + (u64)cp * GCL_PG);
                }
                Hw->CopyCodeReady = FALSE;
            }
        }
        if (limit > base + (16ULL << 20)) {
            Hw->VramFreeBase = base;
            Hw->VramFreeLimit = limit;
            Hw->VramSpans[0].StartPage = base / GCL_PG;
            Hw->VramSpans[0].CountPages = (limit - base) / GCL_PG;
            Hw->VramSpans[0].Used = TRUE;
            Hw->VramReady = TRUE;
        }
    }

    /* Split dynamic VA only, leaving physical VRAM and fixed control VAs
       unchanged. Use absolute page numbers in both allocators. Each
       boundary is a whole PDE1 (big) or PT (small). This reserves space
       for peer imports but does not establish a remote mapping. */
    {
    const ULONG slot = Hw->VaOrdinal % GCL_VA_PARTITIONS;
    const ULONG firstPt = GCL_USER_POOL_START_PAGE / 512U;
    const ULONG pts = GCL_MAX_USER_PTS - firstPt;
    const ULONG loPt = firstPt + pts * slot / GCL_VA_PARTITIONS;
    const ULONG hiPt = firstPt + pts * (slot + 1U) / GCL_VA_PARTITIONS;
    const ULONGLONG loBig = GCL_BIG_PDE1_COUNT * slot / GCL_VA_PARTITIONS;
    const ULONGLONG hiBig = GCL_BIG_PDE1_COUNT * (slot + 1U) / GCL_VA_PARTITIONS;
    RtlZeroMemory(Hw->BigVaSpans, sizeof(Hw->BigVaSpans));
    Hw->BigVaSpans[0].StartPage = loBig * 256ULL * 512ULL;
    Hw->BigVaSpans[0].CountPages = (hiBig - loBig) * 256ULL * 512ULL;
    Hw->BigVaSpans[0].Used = TRUE;

    /* Dynamic small-page range for this GPU. */
    RtlZeroMemory(Hw->FreeSpans, sizeof(Hw->FreeSpans));
    Hw->FreeSpans[0].Start = loPt * 512U;
    Hw->FreeSpans[0].Count = (hiPt - loPt) * 512U;
    }
    Hw->FreeSpans[0].Used  = TRUE;
    Hw->FreeSpanCount = 1;
    Hw->TotalMappedPages = 0;

    Hw->LastWindow = 0xFFFFFFFFU;
    Hw->DataDirty = TRUE;
    Hw->TlbDirty = TRUE;
    GclPublishUmState(Hw);
    {
        LARGE_INTEGER fq;
        KeQueryPerformanceCounter(&fq);
        Hw->QpcFreq = fq.QuadPart ? fq.QuadPart : 10000000LL;
    }
    KeMemoryBarrier();
    GclTlbInvalidate(Hw);
    Hw->TlbDirty = FALSE;
    GclPublishUmState(Hw);
    return 0;
}

#define GCL_LMEM_STACK_HEADROOM 0x240U /* cb[10] = 0x00fffdc0 = 0x01000000 - 0x240 */
static __inline u32 GclLmemHighSize(_In_ ULONG LmemBytes) { return gcl_rs_qmd_lmem_high_size(LmemBytes); }
static __inline u32 GclMaxSmemBytesForBoot0(_In_ u32 Boot0) { return gcl_rs_qmd_max_smem_for_boot0(Boot0); }
static __inline u32 GclSassVersionForBoot0(_In_ u32 Boot0) { return gcl_rs_qmd_sass_ver_for_boot0(Boot0); }
static __inline u32 GclSmemCfgForBytes(_In_ u32 Bytes) { return gcl_rs_qmd_smem_cfg_for_bytes(Bytes); }
static __inline u32 GclUnpackRegs(_In_ u32 Packed, _Out_ u32 *OutBarriers, _Out_ u32 *OutCarveHint)
{ return gcl_rs_qmd_unpack_regs(Packed, OutBarriers, OutCarveHint); }
static __inline void GclApplyQmdPrefetch(_Inout_ u32 *Qmd, _In_ u64 CodeVa, _In_ u32 CodeBytes)
{ gcl_rs_qmd_apply_prefetch(Qmd, 64U, CodeVa, CodeBytes); }
static __inline u32 GclCalcSmemTargetCfgEx(_In_ u32 Boot0, _In_ u32 SmemAligned, _In_ u32 Regs, _In_ u32 Bx, _In_ u32 By, _In_ u32 Bz, _In_ u32 CarveHint)
{ return gcl_rs_qmd_calc_smem_target_cfg(Boot0, SmemAligned, Regs, Bx, By, Bz, CarveHint); }

static NTSTATUS GclHwAllocVramTop(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SizeBytes,
    _Out_ ULONGLONG *GpuVaOut,
    _Out_ ULONGLONG *PhysBaseOut,
    _Out_ ULONG *PageCountOut);

static VOID GclHwFreeLocalMemBacking(_Inout_ GCL_HW_CTX *Hw)
{
    if (!Hw) return;
    if (Hw->LocalMemChunks) {
        ULONG i;
        if (Hw->LocalMemVa && Hw->LocalMemPages) {
            GclHwVmmUnmap(Hw, Hw->LocalMemVa, Hw->LocalMemPages);
        }
        for (i = 0; i < Hw->LocalMemChunkCount; i++) {
            if (Hw->LocalMemChunks[i].IsSys) {
                GclFreeDma(&Hw->LocalMemChunks[i].Dma);
            } else if (Hw->LocalMemChunks[i].Pages) {
                GclHwVmmFreePhys(Hw, Hw->LocalMemChunks[i].PhysBase, Hw->LocalMemChunks[i].Pages);
            }
        }
        if (Hw->LocalMemVa && Hw->LocalMemPages) {
            GclHwVmmFreeVa(Hw, Hw->LocalMemVa, Hw->LocalMemPages);
        }
        ExFreePoolWithTag(Hw->LocalMemChunks, 'mLcG');
        Hw->LocalMemChunks = NULL;
        Hw->LocalMemChunkCount = 0U;
    } else if (Hw->LocalMemVa && Hw->LocalMemPages) {
        GclHwFreeVram(Hw, Hw->LocalMemVa, Hw->LocalMemPhys, Hw->LocalMemPages);
    }
    Hw->LocalMemVa = 0ULL;
    Hw->LocalMemPhys = 0ULL;
    Hw->LocalMemPages = 0U;
    Hw->LocalMemPerTpc = 0ULL;
    Hw->LocalMemPerThread = 0U;
}

static NTSTATUS GclHwMapSysAtVaInternal(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG TargetGpuVa,
    _In_ ULONGLONG PeerBar1Pa,
    _In_ ULONGLONG SizeBytes,
    _In_ BOOLEAN Cached,
    _In_ BOOLEAN DeferTlb);

static NTSTATUS GclHwAllocLocalMemChunked(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG TotalBytes,
    _In_ ULONGLONG VramReserveBytes,
    _Out_ ULONGLONG *GpuVaOut,
    _Out_ ULONG *PagesOut,
    _Out_ GCL_LMEM_CHUNK **ChunksOut,
    _Out_ ULONG *ChunkCountOut)
{
    ULONGLONG va = 0ULL;
    ULONG totalPages = 0U;
    ULONG maxChunks, nChunks = 0U, vramChunks = 0U, sysChunks = 0U;
    GCL_LMEM_CHUNK *chunks = NULL;
    ULONGLONG off = 0ULL;
    NTSTATUS st;

    st = GclHwVmmReserveVa(Hw, TotalBytes, &va, &totalPages);
    if (!NT_SUCCESS(st)) return st;

    maxChunks = (totalPages + 15U) / 16U;
    if (maxChunks < 64U) maxChunks = 64U;
    chunks = (GCL_LMEM_CHUNK *)ExAllocatePool2(
        POOL_FLAG_NON_PAGED, (SIZE_T)maxChunks * sizeof(GCL_LMEM_CHUNK), 'mLcG');
    if (!chunks) {
        GclHwVmmFreeVa(Hw, va, totalPages);
        return STATUS_INSUFFICIENT_RESOURCES;
    }
    RtlZeroMemory(chunks, (SIZE_T)maxChunks * sizeof(GCL_LMEM_CHUNK));

    while (off < TotalBytes) {
        ULONGLONG step = TotalBytes - off;
        ULONGLONG phys = 0ULL;
        ULONG pages = 0U;
        if (step > 0x200000ULL) step = 0x200000ULL;

        st = (GclHwQueryFreeVram(Hw) >= step + VramReserveBytes)
                 ? GclHwVmmAllocPhys(Hw, step, &phys, &pages)
                 : STATUS_INSUFFICIENT_RESOURCES;
        if (NT_SUCCESS(st)) {
            if (nChunks >= maxChunks) {
                GclHwVmmFreePhys(Hw, phys, pages);
                st = STATUS_INSUFFICIENT_RESOURCES;
                goto fail;
            }
            st = GclHwVmmMap(Hw, va + off, phys, pages);
            if (!NT_SUCCESS(st)) {
                GclHwVmmFreePhys(Hw, phys, pages);
                goto fail;
            }
            chunks[nChunks].PhysBase = phys;
            chunks[nChunks].Pages = pages;
            chunks[nChunks].IsSys = FALSE;
            nChunks++;
            vramChunks++;
            off += step;
        } else {
            /* VRAM exhausted/fragmented: back this 2 MiB slice with pinned SysMem DMA segments. */
            ULONGLONG subOff = 0ULL;
            while (subOff < step) {
                ULONGLONG seg = step - subOff;
                GCL_DMA_BUF dma;
                RtlZeroMemory(&dma, sizeof(dma));
                if (seg > 0x40000ULL) seg = 0x40000ULL; /* 256 KiB */
                if (!GclAllocDma(Hw, (ULONG)seg, &dma)) {
                    if (seg > 0x10000ULL) {
                        seg = 0x10000ULL; /* 64 KiB fallback */
                        if (!GclAllocDma(Hw, (ULONG)seg, &dma)) {
                            st = STATUS_INSUFFICIENT_RESOURCES;
                            goto fail;
                        }
                    } else {
                        st = STATUS_INSUFFICIENT_RESOURCES;
                        goto fail;
                    }
                }
                if (nChunks >= maxChunks) {
                    GclFreeDma(&dma);
                    st = STATUS_INSUFFICIENT_RESOURCES;
                    goto fail;
                }
                st = GclHwMapSysAtVaInternal(Hw, va + off + subOff, dma.Pa, seg, TRUE, FALSE);
                if (!NT_SUCCESS(st)) {
                    GclFreeDma(&dma);
                    goto fail;
                }
                chunks[nChunks].PhysBase = dma.Pa;
                chunks[nChunks].Pages = (ULONG)(seg / GCL_PG);
                chunks[nChunks].IsSys = TRUE;
                chunks[nChunks].Dma = dma;
                nChunks++;
                sysChunks++;
                subOff += seg;
            }
            off += step;
        }
    }

#ifdef GCL_LINUX_KMD
    pr_info("gcl_kmd: SLM chunked alloc %llu MiB (vram_chunks=%u sys_chunks=%u)\n",
            (unsigned long long)(TotalBytes >> 20), vramChunks, sysChunks);
#endif
    *GpuVaOut = va;
    *PagesOut = totalPages;
    *ChunksOut = chunks;
    *ChunkCountOut = nChunks;
    return STATUS_SUCCESS;

fail:
    GclHwVmmUnmap(Hw, va, totalPages);
    {
        ULONG i;
        for (i = 0; i < nChunks; i++) {
            if (chunks[i].IsSys) {
                GclFreeDma(&chunks[i].Dma);
            } else if (chunks[i].Pages) {
                GclHwVmmFreePhys(Hw, chunks[i].PhysBase, chunks[i].Pages);
            }
        }
    }
    GclHwVmmFreeVa(Hw, va, totalPages);
    ExFreePoolWithTag(chunks, 'mLcG');
    return st;
}

VOID GclHwReleaseLocalMem(_Inout_ GCL_HW_CTX *Hw)
{
    NTSTATUS wst;
    if (!Hw || !Hw->HwReady || (Hw->LocalMemVa == 0ULL && !Hw->LocalMemChunks)) return;
    wst = GclHwWaitPending(Hw);
    if (!NT_SUCCESS(wst)) return;
    GclHwFreeLocalMemBacking(Hw);
    Hw->PushInit = FALSE;
    Hw->Qmd0Init = FALSE;
    Hw->ChannelStateInit = FALSE; Hw->LastReleaseWfi = FALSE;
    Hw->LastGraphHandle = 0U;
    GclPublishUmState(Hw);
}

static ULONG GclQueryTotalTpcs(_In_ const GCL_HW_CTX *Hw)
{
    if (Hw && Hw->Bar0 && Hw->Bar0Len >= 0x100000U) {
        u32 numGpcs = MmioR32((GCL_HW_CTX *)Hw, 0x022430U) & 0x1fU;
        u32 tpcPerGpc = MmioR32((GCL_HW_CTX *)Hw, 0x022434U) & 0x1fU;
        if (numGpcs > 0U && numGpcs <= 16U && tpcPerGpc > 0U && tpcPerGpc <= 16U) {
            return numGpcs * tpcPerGpc;
        }
    }
    return 0U;
}

static ULONGLONG GclMaxWarpsPerSmForBoot0(_In_ u32 Boot0)
{
    return gcl_hw_max_warps_per_sm(Boot0);
}

static NTSTATUS GclHwEnsureLocalMem(_Inout_ GCL_HW_CTX *Hw, _In_ ULONG MaxLmemBytes)
{
    ULONG perThread;
    ULONGLONG perWarp, perTpc, warpsPerSm, needTpcs, totalBytes;
    ULONGLONG newVa = 0ULL, newPhys = 0ULL;
    ULONG newPages = 0U;
    GCL_LMEM_CHUNK *newChunks = NULL;
    ULONG newChunkCount = 0U;
    ULONG hwTpcs;
    NTSTATUS st = STATUS_INSUFFICIENT_RESOURCES;
    NTSTATUS wst;
    BOOLEAN freedOld = FALSE;

    if (MaxLmemBytes == 0U) return STATUS_SUCCESS;
    if (MaxLmemBytes > 0x00fffda0U) return STATUS_INVALID_PARAMETER;
    ULONG minPerThread = GclLmemHighSize(MaxLmemBytes);
    if (Hw->LocalMemVa != 0ULL && Hw->LocalMemPerThread >= minPerThread) {
        return STATUS_SUCCESS;
    }
    /* Pre-size initial SLM pool to >=1536 B/thread (~189 MiB on 42 TPCs, < old 64-TPC
     * 1024 B pool of 192 MiB) so subsequent larger-frame kernels stay on async UM GPFIFO
     * instead of stalling live non-blocking spin-wait graphs during reallocation.
     * Under tight VRAM pressure, fall back to exact minPerThread (>=2 MiB aligned). */
    perThread = (minPerThread < 1536U) ? 1536U : minPerThread;
    if (!Hw->HwReady || !Hw->VramReady) {
        return STATUS_INSUFFICIENT_RESOURCES;
    }
    wst = GclHwWaitPending(Hw);
    if (!NT_SUCCESS(wst)) return wst;

    /* 32 threads/warp (512B aligned), arch warps/SM, 2 SM/TPC (1 on Turing), 32 KiB aligned */
    warpsPerSm = GclMaxWarpsPerSmForBoot0(Hw->Boot0);
    hwTpcs = GclQueryTotalTpcs(Hw);
    needTpcs = hwTpcs ? (ULONGLONG)hwTpcs : 64ULL;
    (void)warpsPerSm; (void)needTpcs; (void)perWarp;
    for (;;) {
        if (!gcl_hw_slm_pool_layout(Hw->Boot0, perThread, minPerThread, hwTpcs, &perTpc, &totalBytes)) {
            st = STATUS_INSUFFICIENT_RESOURCES;
            break;
        }
        /* Under tight VRAM, shrink pre-size 1536 -> minPerThread first, then use chunked VRAM +
         * L2-cached SysMem DMA while preserving VRAM headroom (256 MiB for >=112 MiB SLM so GPU 0
         * ExpertCache segments fit; 64 MiB for smaller SLM so GPU 1 stays 100% in fast VRAM). */
        {
            ULONGLONG vramReserve = (totalBytes >= (112ULL << 20)) ? (256ULL << 20) : (64ULL << 20);
            if (GclHwQueryFreeVram(Hw) < totalBytes + vramReserve) {
                if (perThread > minPerThread) {
                    perThread = minPerThread;
                    continue;
                }
                st = GclHwAllocLocalMemChunked(Hw, totalBytes, vramReserve, &newVa, &newPages, &newChunks, &newChunkCount);
                if (NT_SUCCESS(st)) {
                    newPhys = 0ULL;
                    break;
                }
            }
        }
        /* Allocate new backing BEFORE freeing old so failure preserves existing LocalMemVa. */
        st = GclHwAllocVramTop(Hw, totalBytes, &newVa, &newPhys, &newPages);
        if (!NT_SUCCESS(st)) {
            /* Under tight VRAM / fragmented top spans, allow falling back to any free span (including BAR1). */
            st = GclHwAllocVramEx(Hw, totalBytes, TRUE, &newVa, &newPhys, &newPages);
        }
        if (!NT_SUCCESS(st) && perThread > minPerThread) {
            perThread = minPerThread;
            continue;
        }
        if (!NT_SUCCESS(st) && (Hw->LocalMemVa != 0ULL || Hw->LocalMemChunks != NULL) && !freedOld) {
            GclHwFreeLocalMemBacking(Hw);
            Hw->PushInit = FALSE;
            Hw->Qmd0Init = FALSE;
            Hw->ChannelStateInit = FALSE; Hw->LastReleaseWfi = FALSE;
            Hw->LastGraphHandle = 0U;
            freedOld = TRUE;
            st = GclHwAllocVramTop(Hw, totalBytes, &newVa, &newPhys, &newPages);
            if (!NT_SUCCESS(st)) {
                st = GclHwAllocVramEx(Hw, totalBytes, TRUE, &newVa, &newPhys, &newPages);
            }
        }
        /* Keep full minPerThread (includes 0x240 stack headroom matching QMD qmd[50]!) via
         * non-contiguous 2 MiB VRAM + SysMem DMA chunks instead of shrinking below minPerThread. */
        if (!NT_SUCCESS(st)) {
            st = GclHwAllocLocalMemChunked(Hw, totalBytes, (totalBytes >= (112ULL << 20)) ? (256ULL << 20) : (64ULL << 20), &newVa, &newPages, &newChunks, &newChunkCount);
            if (NT_SUCCESS(st)) newPhys = 0ULL;
        }
        break;
    }
    if (!NT_SUCCESS(st)) {
#ifdef GCL_LINUX_KMD
        pr_err("gcl_kmd: GclHwEnsureLocalMem FAILED maxLmem=%u perThread=%u totalBytes=%llu freeVram=%llu st=0x%x\n",
               MaxLmemBytes, perThread, (unsigned long long)totalBytes,
               (unsigned long long)GclHwQueryFreeVram(Hw), (unsigned int)st);
#endif
        if (freedOld) GclPublishUmState(Hw);
        return st;
    }
    if (!freedOld && (Hw->LocalMemVa != 0ULL || Hw->LocalMemChunks != NULL)) {
        GclHwFreeLocalMemBacking(Hw);
    }

    Hw->LocalMemVa = newVa;
    Hw->LocalMemPhys = newPhys;
    Hw->LocalMemPages = newPages;
    Hw->LocalMemChunks = newChunks;
    Hw->LocalMemChunkCount = newChunkCount;
    Hw->LocalMemPerTpc = perTpc;
    Hw->LocalMemPerThread = perThread;
    Hw->PushInit = FALSE;
    Hw->Qmd0Init = FALSE;
    Hw->ChannelStateInit = FALSE; Hw->LastReleaseWfi = FALSE;
    Hw->LastGraphHandle = 0U;
    Hw->DataDirty = TRUE;
    GclPublishUmState(Hw);
    return STATUS_SUCCESS;
}

static __inline u32 GclComputeClassForBoot0(_In_ u32 Boot0)
{
    return gcl_hw_compute_class_for_boot0(Boot0);
}
static __inline u32 GclCopyClassForBoot0(_In_ u32 Boot0)
{
    return gcl_hw_copy_class_for_boot0(Boot0);
}
static VOID GclEmitCe2Acquire(_Inout_ GCL_HW_CTX *Hw, _Inout_ u32 *Push, _Inout_ ULONG *Nw)
{
    if (Hw->Ce2Ready && Hw->Ce2PendingTag != 0U && (INT32)(Hw->Ce2PendingTag - Hw->Ce2SyncedOnGrTag) > 0 && Hw->KernelSemBuf.Cpu) {
        volatile u32 *ce2Sem = (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380);
        if ((INT32)(*ce2Sem - Hw->Ce2PendingTag) >= 0) {
            Hw->Ce2SyncedOnGrTag = Hw->Ce2PendingTag;
            Hw->Ce2PendingTag = 0U;
        } else {
            u64 vaCe2Sem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG + 0x380ULL;
            *Nw += gcl_rs_pb_emit_sem_execute(Push + *Nw, 6U, vaCe2Sem, Hw->Ce2PendingTag, 0x00001003U);
            Hw->Ce2SyncedOnGrTag = Hw->Ce2PendingTag;
        }
    }
}

static ULONG GclEmitComputePush(_Inout_ GCL_HW_CTX *Hw, _Out_writes_(64) u32 *Push, _In_ u64 VaQmd)
{
    BOOLEAN needState = (!Hw->ChannelStateInit ||
                         Hw->ChannelStateLmemVa != Hw->LocalMemVa ||
                         Hw->ChannelStateLmemTpc != Hw->LocalMemPerTpc ||
                         Hw->ChannelStateTexGen != Hw->TexPoolGen) ? TRUE : FALSE;
    u32 needCe2 = 0U, ce2Tag = 0U;
    if (Hw->Ce2Ready && Hw->Ce2PendingTag != 0U && (INT32)(Hw->Ce2PendingTag - Hw->Ce2SyncedOnGrTag) > 0 && Hw->KernelSemBuf.Cpu) {
        volatile u32 *ce2Sem = (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380);
        if ((INT32)(*ce2Sem - Hw->Ce2PendingTag) >= 0) {
            Hw->Ce2SyncedOnGrTag = Hw->Ce2PendingTag;
            Hw->Ce2PendingTag = 0U;
        } else {
            needCe2 = 1U;
            ce2Tag = Hw->Ce2PendingTag;
            Hw->Ce2SyncedOnGrTag = Hw->Ce2PendingTag;
        }
    }
    ULONG nw = (ULONG)gcl_hw_emit_compute_push(
        Push, 64U, needCe2, GCL_CTRL_VA_BASE + 12ULL * GCL_PG + 0x380ULL, ce2Tag,
        needState ? 1U : 0U, Hw->ComputeClass, Hw->LocalMemVa, Hw->LocalMemPerTpc,
        Hw->TexPoolBuf.Pa ? 1U : 0U, GCL_TSC_VA, GCL_TIC_VA, VaQmd);
    if (needState) {
        Hw->ChannelStateInit = TRUE;
        Hw->ChannelStateLmemVa = Hw->LocalMemVa;
        Hw->ChannelStateLmemTpc = Hw->LocalMemPerTpc;
        Hw->ChannelStateTexGen = Hw->TexPoolGen;
    }
    return nw;
}

static ULONG GclEmitChannelState(_Inout_ GCL_HW_CTX *Hw, _Out_writes_(32) u32 *Push)
{
    ULONG nw = (ULONG)gcl_hw_emit_channel_state(
        Push, 32U, Hw->ComputeClass, Hw->LocalMemVa, Hw->LocalMemPerTpc,
        Hw->TexPoolBuf.Pa ? 1U : 0U, GCL_TSC_VA, GCL_TIC_VA);
    Hw->ChannelStateInit = TRUE;
    Hw->ChannelStateLmemVa = Hw->LocalMemVa;
    Hw->ChannelStateLmemTpc = Hw->LocalMemPerTpc;
    Hw->ChannelStateTexGen = Hw->TexPoolGen;
    return nw;
}

static VOID GclPublishUmState(_Inout_ GCL_HW_CTX *Hw);
VOID GclHwPublishUmState(_Inout_ GCL_HW_CTX *Hw)
{
    GclPublishUmState(Hw);
}

static VOID GclPublishUmState(_Inout_ GCL_HW_CTX *Hw)
{
    GclSyncFromUmState(Hw);
    if (Hw->KernelSemBuf.Cpu) {
        volatile u32 *umState = (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x100);
        GCL_RS_UM_STATE_PACK_IN packIn;
        u32 words[32];
        ULONG wi;
        if (Hw->HwReady && Hw->ApAddr[1] != 0ULL && Hw->LastWindow == 0xFFFFFFFFU) {
            u32 selUserd = (u32)((Hw->ApAddr[1] & ~(u64)(1048576ULL - 1ULL)) >> 16);
            MmioW32(Hw, GCL_WINDOW, selUserd);
            if (MmioR32(Hw, GCL_WINDOW) == selUserd) {
                Hw->LastWindow = selUserd;
            }
        }
        RtlZeroMemory(&packIn, sizeof(packIn));
        packIn.local_mem_va = Hw->LocalMemVa;
        packIn.local_mem_per_tpc = Hw->LocalMemPerTpc;
        packIn.copy_ext_va = GCL_COPY_EXT_VA;
        packIn.tex_pool_pa = Hw->TexPoolBuf.Pa;
        packIn.channel_state_lmem_va = Hw->ChannelStateLmemVa;
        packIn.channel_state_lmem_tpc = Hw->ChannelStateLmemTpc;
        packIn.next_tag = Hw->NextTag;
        packIn.put = Hw->Put;
        packIn.last_window = Hw->LastWindow;
        packIn.tlb_dirty = Hw->TlbDirty ? 1U : 0U;
        packIn.data_dirty = Hw->DataDirty ? 1U : 0U;
        packIn.next_bank = Hw->NextBank;
        packIn.bank_tag_0 = Hw->BankTag[0];
        packIn.bank_tag_1 = Hw->BankTag[1];
        packIn.pending_tag = Hw->PendingTag;
        packIn.cb3_bytes = Hw->Cb3Bytes;
        packIn.cb4_bytes = Hw->Cb4Bytes;
        packIn.ce_ready = Hw->CeReady ? 1U : 0U;
        packIn.ce_disabled = Hw->CeDisabled ? 1U : 0U;
        packIn.local_mem_per_thread = Hw->LocalMemPerThread;
        packIn.ce2_pending_tag = Hw->Ce2PendingTag;
        packIn.ce2_synced_on_gr_tag = Hw->Ce2SyncedOnGrTag;
        packIn.ce2_ready = Hw->Ce2Ready ? 1U : 0U;
        packIn.ce2_disabled = Hw->Ce2Disabled ? 1U : 0U;
        packIn.ce2_runlist = Hw->Ce2Runlist;
        packIn.compute_class = Hw->ComputeClass;
        packIn.copy_code_ready = Hw->CopyCodeReady ? 1U : 0U;
        packIn.copy_regs = Hw->CopyCodeReady ? GclHwCopyRegs() : 0U;
        packIn.tex_pool_gen = Hw->TexPoolGen;
        packIn.nvdec_ready = Hw->NvdecReady ? 1U : 0U;
        packIn.nvdec_runlist = Hw->NvdecRunlist;
        packIn.nvdec_class = Hw->NvdecClass;
        packIn.nvdec_db = Hw->NvdecDb;
        packIn.nvenc_ready = Hw->NvencReady ? 1U : 0U;
        packIn.nvenc_runlist = Hw->NvencRunlist;
        packIn.nvenc_class = Hw->NvencClass;
        packIn.nvenc_db = Hw->NvencDb;
        packIn.boot0 = Hw->Boot0;
        packIn.channel_state_init = Hw->ChannelStateInit ? 1U : 0U;
        packIn.channel_state_tex_gen = Hw->ChannelStateTexGen;
        packIn.last_release_wfi = Hw->LastReleaseWfi ? 1U : 0U;
        gcl_rs_um_state_pack(&packIn, words);
        umState[0] = words[0];
        umState[1] = words[1];
        for (wi = 3U; wi < 32U; wi++) {
            umState[wi] = words[wi];
        }
        KeMemoryBarrier();
        umState[2] = 0U;
    }
}

static VOID GclSyncFromUmState(_Inout_ GCL_HW_CTX *Hw)
{
    if (Hw->KernelSemBuf.Cpu) {
        volatile u32 *umState = (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x100);
        if (umState[4] & 2U) Hw->DataDirty = TRUE;
        if (umState[2] == 1U) {
            u32 snap[32];
            GCL_RS_UM_STATE_SYNC sync;
            ULONG wi;
            KeMemoryBarrier();
            for (wi = 0U; wi < 32U; wi++) {
                snap[wi] = umState[wi];
            }
            snap[2] = 1U;
            RtlZeroMemory(&sync, sizeof(sync));
            sync.next_tag = Hw->NextTag;
            sync.put = Hw->Put;
            sync.next_bank = Hw->NextBank;
            sync.bank_tag_0 = Hw->BankTag[0];
            sync.bank_tag_1 = Hw->BankTag[1];
            sync.pending_tag = Hw->PendingTag;
            sync.ce2_synced_on_gr_tag = Hw->Ce2SyncedOnGrTag;
            sync.data_dirty = Hw->DataDirty ? 1U : 0U;
            if (gcl_rs_um_state_reconcile(snap, &sync)) {
                Hw->NextTag = sync.next_tag;
                Hw->Put = sync.put;
                Hw->NextBank = sync.next_bank;
                Hw->BankTag[0] = sync.bank_tag_0;
                Hw->BankTag[1] = sync.bank_tag_1;
                Hw->PendingTag = sync.pending_tag;
                Hw->Ce2SyncedOnGrTag = sync.ce2_synced_on_gr_tag;
                if (sync.data_dirty) Hw->DataDirty = TRUE;
                if (sync.channel_state_valid) {
                    Hw->ChannelStateInit = TRUE;
                    Hw->ChannelStateLmemVa = Hw->LocalMemVa;
                    Hw->ChannelStateLmemTpc = Hw->LocalMemPerTpc;
                    Hw->ChannelStateTexGen = Hw->TexPoolGen;
                }
                Hw->LastReleaseWfi = sync.last_release_wfi ? TRUE : FALSE;
                if (sync.invalidate_caches) {
                    Hw->Qmd0Init = FALSE;
                    Hw->PushInit = FALSE;
                    Hw->LastGraphHandle = 0U;
                }
                KeMemoryBarrier();
                umState[2] = 0U;
            }
        }
    }
}

static VOID GclCaptureHangDiag(_Inout_ GCL_HW_CTX *Hw, _In_ u32 WaitTag, _In_ u32 SemVal)
{
    u64 paUserd = Hw->ApAddr[1];
    u32 selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
    u32 offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
    u32 gpGet = 0U, gpPut = 0U;
    if (Hw->Bar0 && Hw->Bar0Len >= 0x410000U) {
        if (Hw->LastWindow != selUserd) {
            MmioW32(Hw, GCL_WINDOW, selUserd);
            Hw->LastWindow = selUserd;
        }
        gpGet = MmioR32(Hw, offUserd + GCL_GP_GET);
        gpPut = MmioR32(Hw, offUserd + GCL_GP_PUT);
        Hw->HangDiag[0] = MmioR32(Hw, 0x100cf8U); /* GA102 NV_PFB_PRI_MMU_FAULT_STATUS */
        Hw->HangDiag[1] = MmioR32(Hw, 0x100e30U); /* NR_FAULT_PUT */
        Hw->HangDiag[2] = MmioR32(Hw, 0x100e2cU); /* NR_FAULT_GET */
        Hw->HangDiag[3] = MmioR32(Hw, 0x100e24U); /* NR_FAULT_LO */
        Hw->HangDiag[4] = MmioR32(Hw, 0x100e28U); /* NR_FAULT_HI */
        Hw->HangDiag[5] = MmioR32(Hw, 0x100e34U); /* NR_FAULT_SIZE */
        Hw->HangDiag[6] = MmioR32(Hw, 0x400100U); /* PGRAPH_INTR */
        Hw->HangDiag[7] = MmioR32(Hw, 0x400700U); /* PGRAPH_STATUS */
        {
            ULONG mi;
            for (mi = 0U; mi < 16U; mi++) {
                Hw->HangMmu[mi] = MmioR32(Hw, 0x100e20U + mi * 4U);
            }
            for (mi = 0U; mi < 8U; mi++) {
                Hw->HangMmu[16U + mi] = MmioR32(Hw, 0x100cf0U + mi * 4U);
            }
        }
    }
    Hw->HangDiag[8]  = WaitTag;
    Hw->HangDiag[9]  = SemVal;
    Hw->HangDiag[10] = (gpGet & 0xFFFFU) | ((gpPut & 0xFFFFU) << 16);
    Hw->HangDiag[11] = (Hw->Put & 0xFFFFU) | ((Hw->LastGraphHandle & 0xFFFFU) << 16);
    Hw->HangDiag[12] = Hw->BankTag[0];
    Hw->HangDiag[13] = Hw->BankTag[1];
    Hw->HangDiag[14] = Hw->Ce2PendingTag;
    Hw->HangDiag[15] = Hw->KernelSemBuf.Cpu ? *(volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380) : 0U;
    Hw->PendingSemVal = ((u64)gpGet << 32) | (u64)SemVal;
    if (Hw->ImageBuf.Cpu) {
        u64 *ring = (u64 *)(Hw->ImageBuf.Cpu + 5U * GCL_PG);
        u32 gi = gpGet & 511U;
        Hw->HangRing[0] = ring[(gi + 511U) & 511U];
        Hw->HangRing[1] = ring[gi];
        Hw->HangRing[2] = ring[(gi + 1U) & 511U];
        RtlZeroMemory(Hw->HangPush, sizeof(Hw->HangPush));
        if (Hw->KernelPushBuf.Cpu) {
            /* When gpGet == gpPut, the last fetched entry is HangRing[0] (gpGet - 1), not HangRing[1]. */
            u64 targetRing = (gpGet == gpPut) ? Hw->HangRing[0] : Hw->HangRing[1];
            u64 pva = targetRing & 0x000000ffffffffffULL;
            u64 pbase = GCL_CTRL_VA_BASE + 208ULL * GCL_PG;
            u64 pend = pbase + (u64)GCL_BATCH_SLOTS * GCL_PG;
            if (pva >= pbase && (pva + 32ULL) <= pend) {
                RtlCopyMemory(Hw->HangPush, Hw->KernelPushBuf.Cpu + (SIZE_T)(pva - pbase), sizeof(Hw->HangPush));
            }
        }
    }
}

static NTSTATUS GclWaitTagLocked(_Inout_ GCL_HW_CTX *Hw, _In_ u32 WaitTag);
static NTSTATUS GclWaitPendingLocked(_Inout_ GCL_HW_CTX *Hw);
static LONG GclExecutePendingKernel(_In_ GCL_HW_CTX *Hw)
{
    ULONG count = Hw->PendingBatchCount ? Hw->PendingBatchCount : 1U;
    u64 vaCode = GCL_CODE_EXT_VA;
    u64 vaCb2  = GCL_CB2_EXT_VA;
    u64 vaSem  = GCL_CTRL_VA_BASE + 12ULL * GCL_PG;
    volatile u32 *sem = (volatile u32 *)Hw->KernelSemBuf.Cpu;
    u64 *ring = (u64 *)(Hw->ImageBuf.Cpu + 5U * GCL_PG);
    u32 tag;
    u32 nextPut;
    BOOLEAN useMeta = (Hw->PendingMeta != NULL);
    ULONG bank = 0U;
    ULONG slotBase = 0U;
    if (count > GCL_BATCH_SLOTS) count = GCL_BATCH_SLOTS;
    GclSyncFromUmState(Hw);
    if (!Hw->PendingLaunch) {
        return -22;
    }
    if (useMeta && count <= (GCL_BATCH_SLOTS / 2U)) {
        bank = Hw->NextBank & 1U;
        Hw->NextBank = bank ^ 1U;
        slotBase = bank * (GCL_BATCH_SLOTS / 2U);
        if (Hw->BankTag[bank]) {
            NTSTATUS wst = GclWaitTagLocked(Hw, Hw->BankTag[bank]);
            if (!NT_SUCCESS(wst)) return -110;
            Hw->BankTag[bank] = 0U;
            if (Hw->PendingTag && (INT32)(*sem - Hw->PendingTag) >= 0) {
                Hw->PendingTag = 0U;
            }
        }
    } else if (Hw->PendingTag) {
        NTSTATUS wst = GclWaitTagLocked(Hw, Hw->PendingTag);
        if (!NT_SUCCESS(wst)) return -110;
        Hw->PendingTag = 0U;
        Hw->BankTag[0] = 0U;
        Hw->BankTag[1] = 0U;
    }
    Hw->LastGraphHandle = 0U;
    u32 prevTag = Hw->PendingTag;
    tag = ++Hw->NextTag;
    nextPut = Hw->Put;
    u64 paUserd = Hw->ApAddr[1];
    u32 selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
    u32 offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
    u64 deadline;
    u64 qpcFreq = Hw->QpcFreq ? (u64)Hw->QpcFreq : 10000000ULL;
    ULONG s, spins = 0U;
    u32 *push = (u32 *)(Hw->KernelPushBuf.Cpu + (SIZE_T)bank * GCL_PG);
    ULONG pushWords = 12U;

    if (!tag) tag = ++Hw->NextTag;
    BOOLEAN codeChanged = FALSE;
    {
        ULONG maxLmem = 0U;
        for (s = 0; s < count; s++) {
            if (Hw->PendingLaunch[s].lmem_bytes > maxLmem) {
                maxLmem = Hw->PendingLaunch[s].lmem_bytes;
            }
        }
        if (maxLmem > 0U && !NT_SUCCESS(GclHwEnsureLocalMem(Hw, maxLmem))) {
            return -12;
        }
    }
    if (!useMeta) {
        if (!Hw->PendingCode || Hw->PendingCodeBytes == 0 || Hw->PendingCodeBytes > GCL_CODE_MAX_BYTES) {
            return -22;
        }
        codeChanged = (Hw->PendingCode != Hw->LastCodePtr || Hw->PendingCodeBytes != Hw->LastCodeBytes);
        if (codeChanged) {
            RtlCopyMemory(Hw->KernelCodeBuf.Cpu, Hw->PendingCode, Hw->PendingCodeBytes);
            if (Hw->PendingCodeBytes < Hw->LastCodeBytes) {
                RtlZeroMemory(Hw->KernelCodeBuf.Cpu + Hw->PendingCodeBytes, Hw->LastCodeBytes - Hw->PendingCodeBytes);
            }
            Hw->LastCodePtr = Hw->PendingCode;
            Hw->LastCodeBytes = Hw->PendingCodeBytes;
        }
        if (Hw->PendingCb2 && Hw->PendingCb2Bytes > 0 && Hw->PendingCb2Bytes <= GCL_CB2_MAX_BYTES) {
            if (Hw->PendingCb2 != Hw->LastCb2Ptr || Hw->PendingCb2Bytes != Hw->LastCb2Bytes) {
                RtlZeroMemory(Hw->KernelCb2Buf.Cpu, GCL_CB2_MAX_BYTES);
                RtlCopyMemory(Hw->KernelCb2Buf.Cpu, Hw->PendingCb2, Hw->PendingCb2Bytes);
                Hw->LastCb2Ptr = Hw->PendingCb2;
                Hw->LastCb2Bytes = Hw->PendingCb2Bytes;
            }
        }
    }

    for (s = 0; s < count; s++) {
        const GCL6_LAUNCH_EX *l = &Hw->PendingLaunch[s];
        ULONG slot = slotBase + s;
        u64 vaCb   = GCL_CTRL_VA_BASE + (16ULL  + (u64)slot * GCL_CB_SLOT_PAGES) * GCL_PG;
        u64 vaQmd  = GCL_CTRL_VA_BASE + (144ULL + (u64)slot) * GCL_PG;
        u32 *cb   = (u32 *)(Hw->KernelCbBuf.Cpu   + (SIZE_T)slot * GCL_CB_SLOT_BYTES);
        u32 *qmd  = (u32 *)(Hw->KernelQmdBuf.Cpu  + (SIZE_T)slot * GCL_PG);
        u32 barriers = 1U, carveHint = 0U;
        u32 regs = GclUnpackRegs(l->regs, &barriers, &carveHint);
        u32 maxSmemCfg = GclSmemCfgForBytes(GclMaxSmemBytesForBoot0(Hw->Boot0));
        u32 smemAligned = (l->shared_bytes + 255U) & ~255U;
        u32 lmemAligned = GclLmemHighSize(l->lmem_bytes);
        u32 smemCfg = GclSmemCfgForBytes(smemAligned);
        u32 targetSmemCfg = GclCalcSmemTargetCfgEx(Hw->Boot0, smemAligned, regs, l->block[0], l->block[1], l->block[2], carveHint);
        BOOLEAN fastQmd0 = (bank == 0U && count == 1U && s == 0U && Hw->Qmd0Init &&
            l->lmem_bytes == 0U &&
            (!useMeta ? !codeChanged
                      : (Hw->PendingMeta[0].Cb2Va == 0ULL && Hw->LastCb2Bytes == 0U &&
                         Hw->LastCodeVa != 0ULL && Hw->LastCodeVa == Hw->PendingMeta[0].CodeVa)));

        gcl_rs_cb0_fill_header(cb, 0x160U / 4U, l->block, l->grid, vaCb);
        if (l->param_bytes && l->param_bytes <= sizeof(l->params)) {
            RtlCopyMemory((PUCHAR)cb + 0x160, l->params, l->param_bytes);
        }

        if (!fastQmd0) {
            GCL_RS_QMD_SPEC spec;
            RtlZeroMemory(&spec, sizeof(spec));
            spec.block[0] = l->block[0]; spec.block[1] = l->block[1]; spec.block[2] = l->block[2];
            spec.grid[0] = l->grid[0]; spec.grid[1] = l->grid[1]; spec.grid[2] = l->grid[2];
            spec.shared_bytes = l->shared_bytes;
            spec.regs_packed = l->regs;
            spec.lmem_bytes = l->lmem_bytes;
            spec.boot0 = Hw->Boot0;
            spec.cb0_va = vaCb;
            spec.cb0_size = 0x160U + 4096U;
            spec.qmd5 = (s == 0 && Hw->DataDirty) ? (0x3fU << 26)
                      : (useMeta ? (s == 0 ? (0x28U << 26) : (0x28U << 26))
                      : (codeChanged ? (0x3fU << 26) : 0U));
            spec.code_va = useMeta ? Hw->PendingMeta[s].CodeVa : vaCode;
            spec.code_bytes = useMeta ? Hw->PendingMeta[s].CodeBytes : Hw->PendingCodeBytes;
            spec.is_last_batch = (s + 1U == count) ? 1U : 0U;
            if (s + 1U < count) {
                spec.next_qmd_va = GCL_CTRL_VA_BASE + (144ULL + (u64)(slot + 1U)) * GCL_PG;
                spec.dep_action = 1U;
            }
            if (s + 1U == count) {
                spec.sem_va = vaSem;
                spec.sem_val = tag;
                spec.sem_release_wfi = 1U;
            }
            if (useMeta && Hw->PendingMeta[s].Cb2Va && Hw->PendingMeta[s].Cb2Bytes > 0U && Hw->PendingMeta[s].Cb2Bytes <= GCL_CB2_MAX_BYTES) {
                spec.cb2_va = Hw->PendingMeta[s].Cb2Va; spec.cb2_bytes = Hw->PendingMeta[s].Cb2Bytes; spec.cb2_inv = 1U;
            } else if (!useMeta && Hw->PendingCb2 && Hw->PendingCb2Bytes > 0U && Hw->PendingCb2Bytes <= GCL_CB2_MAX_BYTES) {
                spec.cb2_va = vaCb2; spec.cb2_bytes = Hw->PendingCb2Bytes; spec.cb2_inv = 1U;
            }
            spec.cb3_va = (useMeta && Hw->PendingMeta[s].Cb3Va && Hw->PendingMeta[s].Cb3Bytes) ? Hw->PendingMeta[s].Cb3Va : GCL_CB3_EXT_VA;
            spec.cb3_bytes = (useMeta && Hw->PendingMeta[s].Cb3Va && Hw->PendingMeta[s].Cb3Bytes) ? Hw->PendingMeta[s].Cb3Bytes : Hw->Cb3Bytes;
            spec.cb3_inv = 1U;
            spec.cb4_va = (useMeta && Hw->PendingMeta[s].Cb4Va && Hw->PendingMeta[s].Cb4Bytes) ? Hw->PendingMeta[s].Cb4Va : GCL_CB4_EXT_VA;
            spec.cb4_bytes = (useMeta && Hw->PendingMeta[s].Cb4Va && Hw->PendingMeta[s].Cb4Bytes) ? Hw->PendingMeta[s].Cb4Bytes : Hw->Cb4Bytes;
            spec.cb4_inv = 1U;
            gcl_rs_qmd_build_node(qmd, 64U, &spec);
        } else {
            qmd[23] = (barriers << 27);
            qmd[5] = (s == 0 && Hw->DataDirty) ? (0x3fU << 26)
                   : (useMeta ? (s == 0 ? (0x28U << 26) : (0x28U << 26))
                   : (codeChanged ? (0x3fU << 26) : 0U));
            qmd[12] = cb[3];
            qmd[13] = cb[4];
            qmd[14] = cb[5];
            qmd[17] = (smemAligned & 0x3ffffU) | (smemCfg << 18) | (maxSmemCfg << 25);
            qmd[18] = (3U << 4) | (cb[0] << 16);
            qmd[19] = cb[1] | (cb[2] << 16);
            qmd[20] = 1U | (regs << 8) | (targetSmemCfg << 17);
            qmd[50] = lmemAligned & 0x00ffffffU;
            qmd[26] = tag;
            {
                u64 vaCb3 = (useMeta && Hw->PendingMeta[s].Cb3Va && Hw->PendingMeta[s].Cb3Bytes) ? Hw->PendingMeta[s].Cb3Va : GCL_CB3_EXT_VA;
                u32 lenCb3 = (useMeta && Hw->PendingMeta[s].Cb3Va && Hw->PendingMeta[s].Cb3Bytes) ? Hw->PendingMeta[s].Cb3Bytes : Hw->Cb3Bytes;
                if (lenCb3 > 0 && lenCb3 <= GCL_CB3_MAX_BYTES) {
                    u32 c3Units = (lenCb3 + 15U) / 16U;
                    qmd[20] |= (1U << 3);
                    qmd[38] = (u32)vaCb3;
                    qmd[39] = (u32)(vaCb3 >> 32) | (1U << 18) | (c3Units << 19);
                }
            }
            {
                u64 vaCb4 = (useMeta && Hw->PendingMeta[s].Cb4Va && Hw->PendingMeta[s].Cb4Bytes) ? Hw->PendingMeta[s].Cb4Va : GCL_CB4_EXT_VA;
                u32 lenCb4 = (useMeta && Hw->PendingMeta[s].Cb4Va && Hw->PendingMeta[s].Cb4Bytes) ? Hw->PendingMeta[s].Cb4Bytes : Hw->Cb4Bytes;
                if (lenCb4 > 0 && lenCb4 <= GCL_CB4_MAX_BYTES) {
                    u32 c4Units = (lenCb4 + 15U) / 16U;
                    qmd[20] |= (1U << 4);
                    qmd[40] = (u32)vaCb4;
                    qmd[41] = (u32)(vaCb4 >> 32) | (1U << 18) | (c4Units << 19);
                }
            }
        }

        if (s == 0U) {
            ULONG preNw = 0U;
            if (!Hw->LastReleaseWfi && prevTag != 0U && tag != 1U && (INT32)(*sem - prevTag) < 0) {
                preNw += gcl_rs_pb_emit_sem_execute(push + preNw, 6U, vaSem, prevTag, 0x00000003U); /* ACQ_CIRC_GEQ */
            }
            pushWords = preNw + GclEmitComputePush(Hw, push + preNw, vaQmd);
            if (bank == 0U) Hw->PushInit = TRUE;
        }
    }
    if (bank == 0U) {
        Hw->Qmd0Init = (count == 1U && (!useMeta ? (Hw->PendingCb2Bytes == 0U) : (Hw->PendingMeta[0].Cb2Va == 0ULL)));
        if (Hw->Qmd0Init) {
            Hw->LastCodeVa = useMeta ? Hw->PendingMeta[0].CodeVa : vaCode;
            Hw->LastCb2Bytes = 0U;
        } else {
            Hw->LastCodeVa = 0ULL;
        }
    }

    {
        u64 vaPush = GCL_CTRL_VA_BASE + (208ULL + (u64)bank) * GCL_PG;
        ring[nextPut] = vaPush | ((u64)pushWords << 42);
        nextPut = (nextPut + 1U) % 512U;
    }

    if (tag == 1U) *sem = 0;
    if (Hw->TlbDirty) { GclTlbInvalidate(Hw); Hw->TlbDirty = FALSE; }
    KeMemoryBarrier();

    if (Hw->LastWindow != selUserd) {
        MmioW32(Hw, GCL_WINDOW, selUserd);
        if (MmioR32(Hw, GCL_WINDOW) != selUserd) return -5;
        Hw->LastWindow = selUserd;
    }
    MmioW32(Hw, offUserd + GCL_GP_PUT, nextPut);
    _ReadWriteBarrier();
    MmioW32(Hw, GCL_DOORBELL, Hw->Runlist << 16);
    Hw->Put = nextPut;

    Hw->DataDirty = FALSE;
    Hw->LastReleaseWfi = FALSE;
    if (Hw->PendingAsync) {
        Hw->PendingAsync = FALSE;
        Hw->PendingTag = tag;
        if (useMeta && count <= (GCL_BATCH_SLOTS / 2U)) {
            Hw->BankTag[bank] = tag;
        } else {
            Hw->BankTag[0] = tag;
            Hw->BankTag[1] = tag;
        }
        GclPublishUmState(Hw);
        return 0;
    }
    deadline = 0ULL;
    while ((INT32)(*sem - tag) < 0) {
        if ((++spins & 511U) == 0U) {
            u64 now = (u64)KeQueryPerformanceCounter(NULL).QuadPart;
            if (!deadline) deadline = now + (qpcFreq * 3ULL);
            else if (now >= deadline) {
                if (Hw->LastWindow != selUserd) {
                    MmioW32(Hw, GCL_WINDOW, selUserd);
                    Hw->LastWindow = selUserd;
                }
                GclCaptureHangDiag(Hw, tag, *sem);
                Hw->SeqDiag[0] = MmioR32(Hw, 0x400100U); /* PGRAPH_INTR */
                Hw->SeqDiag[1] = MmioR32(Hw, 0x400108U); /* PGRAPH_EXCEPTION */
                Hw->SeqDiag[2] = MmioR32(Hw, 0x400700U); /* PGRAPH_STATUS */
                Hw->SeqDiag[3] = MmioR32(Hw, 0x400704U); /* PGRAPH_TRAPPED_ADDR */
                Hw->PendingTag = 0U;
                Hw->BankTag[0] = 0U;
                Hw->BankTag[1] = 0U;
                Hw->NextBank = 0U;
                Hw->PushInit = FALSE;
                Hw->Qmd0Init = FALSE;
                Hw->ChannelStateInit = FALSE; Hw->LastReleaseWfi = FALSE;
                Hw->LastGraphHandle = 0U;
                Hw->LastWindow = 0xFFFFFFFFU;
                Hw->TlbDirty = TRUE;
                GclPublishUmState(Hw);
                return -110;
            }
            if (spins >= 512U) YieldProcessor();
        }
    }
    Hw->PendingSemVal = *sem;
    GclPublishUmState(Hw);
    return 0;
}

/* ===== 23 C callbacks for gcl_policy.obj ===== */

u32 GclWinEngineRead(void *p, u32 reg)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    if (Hw->Bad || (reg & 3U)) return 0xFFFFFFFFu;
    if (reg == 0xffef1454U) {
        Hw->Reads++;
        return MmioR32(Hw, 0x1454U);
    }
    Hw->Reads++;
    return MmioR32(Hw, 0x110000U + reg);
}

void GclWinEngineWrite(void *p, u32 reg, u32 value)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    if (Hw->Bad) return;
    Hw->Writes++;
    MmioW32(Hw, 0x110000U + reg, value);
}

int GclWinEngineMaster(void *p, UCHAR on)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    USHORT cmd = 0;
    ULONG rw;

    if (!Hw->HasBusIf) return -5;
    if (on) {
        KeMemoryBarrier();
        Hw->Master = TRUE;
    }
    rw = Hw->BusIf.GetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, &cmd, 4, sizeof(cmd));
    if (rw != sizeof(cmd) || cmd == 0xFFFFU) return -5;
    if (on) cmd |= 0x0004U;
    else    cmd &= (USHORT)~0x0004U;
    rw = Hw->BusIf.SetBusData(Hw->BusIf.Context, PCI_WHICHSPACE_CONFIG, &cmd, 4, sizeof(cmd));
    if (rw != sizeof(cmd)) return -5;
    if (!on) {
        Hw->Master = FALSE;
        KeStallExecutionProcessor(50);
    }
    return 0;
}

u64 GclWinEngineTime(void)
{
    LARGE_INTEGER freq, cnt;
    u64 q, f;
    cnt = KeQueryPerformanceCounter(&freq);
    q = (u64)cnt.QuadPart;
    f = (u64)freq.QuadPart;
    return (q / f) * 1000000ULL + ((q % f) * 1000000ULL) / f;
}

void GclWinEngineWait(u32 us)
{
    if (us <= 2000) {
        KeStallExecutionProcessor(us);
    } else {
        LARGE_INTEGER dt;
        dt.QuadPart = -10LL * (LONGLONG)us;
        KeDelayExecutionThread(KernelMode, FALSE, &dt);
    }
}

int GclWinLivePlatform(void *p, u64 *out)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    if (!out) return -19;
    RtlCopyMemory(out, Hw->Args, sizeof(Hw->Args));
    return 0;
}

int GclWinLiveLaunch(void *p, u32 lo, u32 hi)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    u64 metadata = ((u64)hi << 32) | lo;
    if (metadata != Hw->Dma[3] || Hw->Bad || Hw->Master) return -5;
    Hw->Launched = TRUE;
    KeMemoryBarrier();
    return gcl_ga102_booter(Hw, Hw->Boot0, Hw->Meta, (const u32 (*)[8])Hw->Desc, Hw->Dma, 1, Hw->StartStats);
}

void GclWinLiveSync(void *p, u32 op)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    if (op == 2) {
        KeMemoryBarrier();
        MmioW32(Hw, 0x110c00U, 0);
        Hw->Writes++;
    } else {
        KeMemoryBarrier();
    }
}

void GclWinSeqTrace(void *p, u32 index, u32 op, u32 addr)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    if (!index) { Hw->SeqRuns++; Hw->SeqT0 = GclWinEngineTime(); }
    Hw->SeqT1 = GclWinEngineTime();
    Hw->SeqOp = op;
    Hw->SeqAddr = addr;
    Hw->SeqCount = index + 1;
}

int GclWinSeqCore(void *p, u32 op)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    int rc;
    if (op < 5 || op > 8) return -1;
    rc = gcl_ga102_seq_core(Hw, op, Hw->Boot0, Hw->Dma[6], (u32)Hw->Dma[7]);
    if (rc != 0) {
        Hw->SeqDiag[0] = MmioR32(Hw, 0x840100U); /* SEC2 CPUCTL */
        Hw->SeqDiag[1] = MmioR32(Hw, 0x840040U); /* SEC2 MBOX0 */
        Hw->SeqDiag[2] = MmioR32(Hw, 0x111388U); /* GSP RISCV */
        Hw->SeqDiag[3] = MmioR32(Hw, 0x110040U); /* GSP MBOX0 */
    }
    return rc;
}

u32 GclWinSeqReg(void *p, u32 addr)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    if (addr != 0x110040U && addr != 0x110118U) return 0xFFFFFFFFu;
    return GclWinEngineRead(Hw, addr - 0x110000U);
}

int GclWinSeqPut(void *p, u32 addr, u32 value)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    GclWinEngineWrite(Hw, addr - 0x110000U, value);
    return Hw->Bad ? -5 : 0;
}

int GclWinVmRoot(void *p, u64 *out)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    if (!out) return -1;
    out[0] = Hw->ImageBuf.Pa;
    out[1] = 4ULL;
    out[2] = GCL_GR_STEP - 6U;
    KeMemoryBarrier();
    return 0;
}

void GclWinVmRecord(void *p, const u32 *words)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    if (words) RtlCopyMemory(Hw->VmWords, words, sizeof(Hw->VmWords));
}

int GclWinPraminOpen(void *p, u64 a, u64 b, u32 write, u32 methods)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    UNREFERENCED_PARAMETER(write);
    UNREFERENCED_PARAMETER(methods);
    Hw->ApSaved = MmioR32(Hw, GCL_WINDOW);
    if (!GclPraminValid(Hw->ApSaved)) return -19;
    Hw->ApCurWin = Hw->ApSaved;
    Hw->ApAddr[0] = a;
    Hw->ApAddr[1] = b;
    Hw->ApUsed = TRUE;
    Hw->ApActive = TRUE;
    return 0;
}

int GclWinPraminIo(void *p, u32 op, u32 slot, u8 *buf)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    u64 pa;
    u32 sel, off, i;

    if (!Hw->ApActive || op > 3 || slot > 2) return -1;
    if (op == 3) {
        Hw->ApActive = FALSE;
        MmioW32(Hw, GCL_WINDOW, Hw->ApSaved);
        Hw->ApClosed = (MmioR32(Hw, GCL_WINDOW) == Hw->ApSaved);
        return Hw->ApClosed ? 0 : -5;
    }
    if (op == 2) return GclPraminFlush(Hw);
    pa = Hw->ApAddr[slot];
    sel = (u32)((pa & ~(u64)(1048576ULL - 1ULL)) >> 16);
    off = GCL_APERTURE + (u32)(pa & (1048576ULL - 1ULL));
    MmioW32(Hw, GCL_WINDOW, sel);
    Hw->ApCurWin = sel;
    if (MmioR32(Hw, GCL_WINDOW) != sel) return -5;
    for (i = 0; i < GCL_PG; i += 4U) {
        if (op) MmioW32(Hw, off + i, *(const u32 *)(buf + i));
        else    *(u32 *)(buf + i) = MmioR32(Hw, off + i);
    }
    return 0;
}

int GclWinGrPrepare(void *p, u64 pa, u64 bytes, const u32 *sizes, u32 mapped)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    int rc;
    Hw->GrPa = pa;
    Hw->GrBytes = bytes;
    Hw->GrMapped = mapped;
    RtlCopyMemory(Hw->GrSizes, sizes, sizeof(Hw->GrSizes));
    rc = gcl_gr_tables(Hw->GrBuf.Cpu, GCL_GR_TABLES, Hw->GrBuf.Pa, pa, sizes, 1);
    if (rc == 0) Hw->GrSealed = TRUE;
    return rc;
}

static int GclGrVram(_In_ GCL_HW_CTX *Hw, _In_ BOOLEAN Restore)
{
    u32 orig = MmioR32(Hw, GCL_WINDOW), sel;
    size_t off, chunk;

    if (!Hw->GrSealed || !Hw->GrBytes) return -5;
    if (!Restore && !Hw->GrSaved) {
        Hw->GrSaved = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, (SIZE_T)(Hw->GrBytes + 4 * GCL_PG + GCL_GR_GOLD), 'rGlG');
        if (!Hw->GrSaved) return -12;
    }
    for (off = 0; off < (size_t)Hw->GrBytes; off += chunk) {
        u64 pa = Hw->GrPa + off;
        u32 within = (u32)(pa & (1048576ULL - 1ULL));
        u32 i;
        chunk = (size_t)(1048576ULL - within);
        if (chunk > (size_t)Hw->GrBytes - off) chunk = (size_t)Hw->GrBytes - off;
        sel = (u32)((pa - within) >> 16);
        MmioW32(Hw, GCL_WINDOW, sel);
        if (MmioR32(Hw, GCL_WINDOW) != sel) return -5;
        for (i = 0; i < (u32)chunk; i += 4U) {
            if (!Restore) *(u32 *)(Hw->GrSaved + off + i) = MmioR32(Hw, GCL_APERTURE + within + i);
            else          MmioW32(Hw, GCL_APERTURE + within + i, *(const u32 *)(Hw->GrSaved + off + i));
        }
        if (Restore && GclPraminFlush(Hw) != 0) return -5;
    }
    if (!Restore) {
        Hw->GrBacked = TRUE;
        for (off = 0; off < (size_t)Hw->GrBytes; off += chunk) {
            u64 pa = Hw->GrPa + off;
            u32 within = (u32)(pa & (1048576ULL - 1ULL));
            u32 i;
            chunk = (size_t)(1048576ULL - within);
            if (chunk > (size_t)Hw->GrBytes - off) chunk = (size_t)Hw->GrBytes - off;
            sel = (u32)((pa - within) >> 16);
            MmioW32(Hw, GCL_WINDOW, sel);
            for (i = 0; i < (u32)chunk; i += 4U) MmioW32(Hw, GCL_APERTURE + within + i, 0);
            if (GclPraminFlush(Hw) != 0) return -5;
        }
    } else {
        Hw->GrRestored = TRUE;
    }
    MmioW32(Hw, GCL_WINDOW, orig);
    return 0;
}

static int GclGrBootstrap(_In_ GCL_HW_CTX *Hw, _In_ BOOLEAN Restore)
{
    PUCHAR saved = Hw->GrSaved + Hw->GrBytes;
    u32 i, j;

    if (!Restore) {
        u64 pd = Hw->GrPa + Hw->GrBytes - GCL_GR_GOLD;
        PUCHAR staging = saved + 4 * GCL_PG;
        if (gcl_gr_pdb((u64 *)staging, GCL_GR_GOLD, pd, Hw->GrPa, Hw->GrSizes) != 0) return -22;
        for (i = 0; i < GCL_GR_GOLD / GCL_PG; i++) {
            u64 pa = pd + (u64)i * GCL_PG;
            u32 sel = (u32)((pa & ~(u64)(1048576ULL - 1ULL)) >> 16);
            u32 off = GCL_APERTURE + (u32)(pa & (1048576ULL - 1ULL));
            MmioW32(Hw, GCL_WINDOW, sel);
            for (j = 0; j < GCL_PG; j += 4U) {
                MmioW32(Hw, off + j, *(const u32 *)(staging + (size_t)i * GCL_PG + j));
            }
            if (GclPraminFlush(Hw) != 0) return -5;
        }
    }
    for (i = 0; i < 2; i++) {
        u64 pa = Hw->ApAddr[i];
        u32 sel = (u32)((pa & ~(u64)(1048576ULL - 1ULL)) >> 16);
        u32 off = GCL_APERTURE + (u32)(pa & (1048576ULL - 1ULL));
        MmioW32(Hw, GCL_WINDOW, sel);
        for (j = 0; j < GCL_PG; j += 4U) {
            if (Restore) MmioW32(Hw, off + j, *(const u32 *)(saved + (size_t)i * GCL_PG + j));
            else         *(u32 *)(saved + (size_t)i * GCL_PG + j) = MmioR32(Hw, off + j);
        }
        if (Restore && GclPraminFlush(Hw) != 0) return -5;
        if (!Restore) {
            for (j = 0; j < GCL_PG; j += 4U) MmioW32(Hw, off + j, 0);
            if (GclPraminFlush(Hw) != 0) return -5;
        }
    }
    if (!Restore && Hw->ApAddr[1] != 0ULL) {
        for (i = 1U; i <= 7U; i++) {
            u64 pa = Hw->ApAddr[1] + (u64)i * GCL_PG;
            u32 sel = (u32)((pa & ~(u64)(1048576ULL - 1ULL)) >> 16);
            u32 off = GCL_APERTURE + (u32)(pa & (1048576ULL - 1ULL));
            MmioW32(Hw, GCL_WINDOW, sel);
            for (j = 0; j < GCL_PG; j += 4U) MmioW32(Hw, off + j, 0);
            if (GclPraminFlush(Hw) != 0) return -5;
        }
    }
    MmioW32(Hw, GCL_WINDOW, Hw->ApSaved);
    return 0;
}

int GclWinGrRestore(void *p) { return GclGrVram((GCL_HW_CTX *)p, TRUE); }
int GclWinCeData(void *p, u64 pa, u32 pg) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(pa); UNREFERENCED_PARAMETER(pg); return 0; }
int GclWinCeRun(void *p, u32 rl, u32 j, u32 d) { UNREFERENCED_PARAMETER(p); UNREFERENCED_PARAMETER(rl); UNREFERENCED_PARAMETER(j); UNREFERENCED_PARAMETER(d); return 0; }
int GclWinCeRestore(void *p) { UNREFERENCED_PARAMETER(p); return 0; }

int GclWinCeReady(void *p, u64 *method)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    int rc;
    if (!method || !Hw->MethodBuf.Pa) return -22;
    rc = GclGrVram(Hw, FALSE);
    if (rc == 0) rc = GclGrBootstrap(Hw, FALSE);
    if (rc == 0) {
        KeMemoryBarrier();
        *method = Hw->MethodBuf.Pa;
    }
    return rc;
}

/* ===== GSP-RM-safe Direct BAR1 VRAM window (patches under GSP-RM's bar1_pde root) ===== */
static u32 GclBar1PraminR32(_In_ GCL_HW_CTX *Hw, _In_ u64 Pa)
{
    u32 sel = (u32)((Pa & ~(1048576ULL - 1ULL)) >> 16);
    u32 off = GCL_APERTURE + (u32)(Pa & (1048576ULL - 1ULL));
    MmioW32(Hw, GCL_WINDOW, sel);
    (void)MmioR32(Hw, GCL_WINDOW);
    return MmioR32(Hw, off);
}

static VOID GclBar1PraminW32(_In_ GCL_HW_CTX *Hw, _In_ u64 Pa, _In_ u32 Val)
{
    u32 sel = (u32)((Pa & ~(1048576ULL - 1ULL)) >> 16);
    u32 off = GCL_APERTURE + (u32)(Pa & (1048576ULL - 1ULL));
    MmioW32(Hw, GCL_WINDOW, sel);
    (void)MmioR32(Hw, GCL_WINDOW);
    MmioW32(Hw, off, Val);
}

static u64 GclBar1PraminR64(_In_ GCL_HW_CTX *Hw, _In_ u64 Pa)
{
    u32 lo = GclBar1PraminR32(Hw, Pa);
    u32 hi = GclBar1PraminR32(Hw, Pa + 4ULL);
    return ((u64)hi << 32) | (u64)lo;
}

static VOID GclBar1PraminW64(_In_ GCL_HW_CTX *Hw, _In_ u64 Pa, _In_ u64 Val)
{
    GclBar1PraminW32(Hw, Pa, (u32)(Val & 0xffffffffULL));
    GclBar1PraminW32(Hw, Pa + 4ULL, (u32)(Val >> 32));
}

static BOOLEAN GclBar1WaitBindIdle(_In_ GCL_HW_CTX *Hw)
{
    ULONG i;
    for (i = 0; i < 100000U; i++) {
        u32 st = MmioR32(Hw, 0x00b80f50U);
        if (!GclPraminValid(st)) return FALSE;
        if ((st & 3U) == 0U) return TRUE;
        if (i < 64U) YieldProcessor();
        else KeStallExecutionProcessor(1);
    }
    return FALSE;
}

static BOOLEAN GclBar1UpdateRoot(_In_ GCL_HW_CTX *Hw, _In_ u64 RootPa, _In_ u64 Entry, _In_ u32 BlkReg)
{
    GCL_BAR1_REBIND_SEQ seq;
    u32 invCmd;
    BOOLEAN ampereRebind;
    BOOLEAN writePdb;
    u32 invPdb, invUpper;
    ULONG i;
    RtlZeroMemory(&seq, sizeof(seq));
    if (gcl_bar1_rebind_seq(Hw->Boot0, BlkReg, Hw->VramBytes, RootPa, &seq)) {
        ampereRebind = (seq.NeedsAmpereRebind != 0U);
        invCmd = seq.InvCmd;
        writePdb = (seq.WritePdbRegs != 0U);
        invPdb = seq.InvPdb;
        invUpper = seq.InvUpper;
    } else {
        ampereRebind = (gcl_bar1_is_ampere(Hw->Boot0) != 0U);
        invCmd = gcl_bar1_inv_cmd(Hw->Boot0);
        writePdb = (invCmd != 0x80000003U);
        invPdb = (u32)(((RootPa >> 12) & 0x0fffffffULL) << 4);
        invUpper = (u32)((RootPa >> 40) & 0xfffffULL);
    }
    GclBar1PraminW64(Hw, RootPa, Entry);
    if (GclPraminFlush(Hw) != 0) return FALSE;
    if (writePdb) {
        if (GclBar1PraminR64(Hw, RootPa) != Entry) return FALSE;
    }
    if (ampereRebind) {
        if (!GclBar1WaitBindIdle(Hw)) return FALSE;
        MmioW32(Hw, 0x00b80f40U, BlkReg);
        if (GclPraminFlush(Hw) != 0) return FALSE;
        if (!GclBar1WaitBindIdle(Hw)) return FALSE;
    }
    for (i = 0; i < 40000U; i++) {
        if ((MmioR32(Hw, GCL_INV_CMD) & 0x80000000U) == 0U) break;
        YieldProcessor();
    }
    KeMemoryBarrier();
    if (writePdb) {
        MmioW32(Hw, GCL_INV_PDB, invPdb);
        MmioW32(Hw, GCL_INV_UPPER, invUpper);
    }
    MmioW32(Hw, GCL_INV_CMD, invCmd);
    for (i = 0; i < 40000U; i++) {
        if ((MmioR32(Hw, GCL_INV_CMD) & 0x80000000U) == 0U) break;
        YieldProcessor();
    }
    KeMemoryBarrier();
    return TRUE;
}

static VOID GclBar1SetupWindow(_Inout_ GCL_HW_CTX *Hw)
{
    u32 savedWin, blkReg, lo, hi, got = 0U, back = 0U;
    u64 instPa, rootPa, oldRoot, newRoot, i;
    GCL_BAR1_PLAN plan;
    GCL_BAR1_REBIND_SEQ seq;
    u64 *pd2Cpu = NULL, *pd1Cpu = NULL, *pd0Cpu = NULL;

    Hw->Bar1MappedBasePa = 0ULL;
    Hw->Bar1MappedBytes = 0ULL;
    Hw->Bar1RootPa = 0ULL;
    Hw->Bar1SavedRoot = 0ULL;
    Hw->Bar1WindowActive = FALSE;
    Hw->Bar1Diag = 0ULL;

    if (!Hw->VramReady || !Hw->Bar1 || Hw->Bar1Len < (4ULL << 20) || Hw->VramBytes < (64ULL << 20)) {
        Hw->Bar1Diag = 1ULL;
        return;
    }

    blkReg = MmioR32(Hw, 0x00b80f40U);
    instPa = gcl_bar1_rebind_check(blkReg, Hw->VramBytes);
    if (!instPa) {
        Hw->Bar1Diag = ((u64)blkReg << 32) | 2ULL;
        return;
    }

    savedWin = MmioR32(Hw, GCL_WINDOW);
    if (!GclPraminValid(savedWin)) {
        Hw->Bar1Diag = 3ULL;
        return;
    }

    lo = GclBar1PraminR32(Hw, instPa + 0x200ULL);
    hi = GclBar1PraminR32(Hw, instPa + 0x204ULL);
    rootPa = ((u64)hi << 32) | ((u64)lo & 0xfffff000ULL);
    RtlZeroMemory(&seq, sizeof(seq));
    if (!rootPa || !gcl_bar1_rebind_seq(Hw->Boot0, blkReg, Hw->VramBytes, rootPa, &seq)) {
        Hw->Bar1Diag = ((u64)lo << 32) | 3ULL;
        goto out_win;
    }

    oldRoot = GclBar1PraminR64(Hw, rootPa);
    if ((u32)oldRoot == 0xffffffffU || (u32)(oldRoot >> 32) == 0xffffffffU) {
        Hw->Bar1Diag = 4ULL;
        goto out_win;
    }

    RtlZeroMemory(&plan, sizeof(plan));
    if (!Hw->VramSpans[0].Used ||
        !gcl_bar1_plan((u64)Hw->Bar1Len, Hw->VramBytes, Hw->VramFreeBase, Hw->VramFreeLimit,
                       Hw->VramSpans[0].StartPage, Hw->VramSpans[0].CountPages, &plan)) {
        Hw->Bar1Diag = 5ULL;
        goto out_win;
    }

    /* Carve PD2, PD1, PD0[0..NPd0-1] from the very top of free VRAM */
    Hw->VramSpans[0].CountPages = plan.NewSpanPages;
    Hw->VramFreeLimit = plan.NewFreeLimit;

    if (plan.NPd0 > 0ULL && plan.NPd0 <= 512ULL) {
        pd2Cpu = (u64 *)ExAllocatePool2(POOL_FLAG_NON_PAGED, GCL_PG, '1BrG');
        pd1Cpu = (u64 *)ExAllocatePool2(POOL_FLAG_NON_PAGED, GCL_PG, '1BrG');
        pd0Cpu = (u64 *)ExAllocatePool2(POOL_FLAG_NON_PAGED, (SIZE_T)(plan.NPd0 * GCL_PG), '1BrG');
    }
    if (pd2Cpu && pd1Cpu && pd0Cpu &&
        gcl_bar1_build_tables(&plan, pd2Cpu, pd1Cpu, pd0Cpu, (SIZE_T)(plan.NPd0 * 512ULL))) {
        for (i = 0; i < 512ULL; i++) {
            GclBar1PraminW64(Hw, plan.Pd2Pa + i * 8ULL, pd2Cpu[i]);
            GclBar1PraminW64(Hw, plan.Pd1Pa + i * 8ULL, pd1Cpu[i]);
        }
        for (i = 0; i < plan.NPd0 * 512ULL; i++) {
            GclBar1PraminW64(Hw, plan.Pd0Pa + i * 8ULL, pd0Cpu[i]);
        }
    } else {
        for (i = 0; i < plan.TotalPages * GCL_PG; i += 4ULL) {
            GclBar1PraminW32(Hw, plan.Pd2Pa + i, 0U);
        }
        for (i = 0; i < (plan.MapBytes >> 21); i++) {
            u64 pte = gcl_mmu_bar1_pte_vid(plan.MapBase + (i << 21));
            u64 slotOff = gcl_bar1_pd0_slot_offset(i);
            GclBar1PraminW64(Hw, plan.Pd0Pa + slotOff, pte);
        }
        for (i = 0; i < plan.NPd0; i++) {
            GclBar1PraminW64(Hw, plan.Pd1Pa + i * 8ULL, gcl_mmu_pde_vid(plan.Pd0Pa + i * GCL_PG));
        }
        GclBar1PraminW64(Hw, plan.Pd2Pa, gcl_mmu_pde_vid(plan.Pd1Pa));
    }
    if (pd2Cpu) { ExFreePoolWithTag(pd2Cpu, '1BrG'); pd2Cpu = NULL; }
    if (pd1Cpu) { ExFreePoolWithTag(pd1Cpu, '1BrG'); pd1Cpu = NULL; }
    if (pd0Cpu) { ExFreePoolWithTag(pd0Cpu, '1BrG'); pd0Cpu = NULL; }

    if (GclPraminFlush(Hw) != 0) {
        Hw->Bar1Diag = 7ULL;
        goto out_win;
    }

    newRoot = gcl_mmu_pde_vid(plan.Pd2Pa);
    if (!GclBar1UpdateRoot(Hw, rootPa, newRoot, blkReg)) {
        (void)GclBar1UpdateRoot(Hw, rootPa, oldRoot, blkReg);
        Hw->Bar1Diag = 7ULL;
        goto out_win;
    }

    /* Bidirectional BAR1 <-> PRAMIN verification before publishing */
    GclBar1PraminW32(Hw, plan.MapBase + 0ULL, 0x6a102b1aU);
    GclBar1PraminW32(Hw, plan.MapBase + 4ULL, 0U);
    (void)GclPraminFlush(Hw);
    got = READ_REGISTER_ULONG((volatile ULONG *)(Hw->Bar1 + 0));
    WRITE_REGISTER_ULONG((volatile ULONG *)(Hw->Bar1 + 4), 0x51de0ba1U);
    (void)READ_REGISTER_ULONG((volatile ULONG *)(Hw->Bar1 + 4));
    back = GclBar1PraminR32(Hw, plan.MapBase + 4ULL);
    GclBar1PraminW32(Hw, plan.MapBase + 0ULL, 0U);
    GclBar1PraminW32(Hw, plan.MapBase + 4ULL, 0U);
    (void)GclPraminFlush(Hw);

    if (got == 0x6a102b1aU && back == 0x51de0ba1U) {
        Hw->Bar1MappedBasePa = plan.MapBase;
        Hw->Bar1MappedBytes = plan.MapBytes;
        Hw->Bar1RootPa = rootPa;
        Hw->Bar1Pd0Pa = plan.Pd0Pa;
        Hw->Bar1SavedRoot = oldRoot;
        Hw->Bar1WindowActive = TRUE;
        Hw->Bar1Diag = 0x100ULL;
    } else {
        (void)GclBar1UpdateRoot(Hw, rootPa, oldRoot, blkReg);
        Hw->Bar1Diag = ((u64)got << 32) | ((u64)(back & 0xffffU) << 16) | 8ULL;
    }

out_win:
    if (pd2Cpu) ExFreePoolWithTag(pd2Cpu, '1BrG');
    if (pd1Cpu) ExFreePoolWithTag(pd1Cpu, '1BrG');
    if (pd0Cpu) ExFreePoolWithTag(pd0Cpu, '1BrG');
    MmioW32(Hw, GCL_WINDOW, savedWin);
    (void)MmioR32(Hw, GCL_WINDOW);
}

static VOID GclBar1RestoreWindow(_Inout_ GCL_HW_CTX *Hw)
{
    u32 savedWin, blkReg;
    if (!Hw->Bar1WindowActive || !Hw->Bar1RootPa) return;
    Hw->Bar1WindowActive = FALSE;
    blkReg = MmioR32(Hw, 0x00b80f40U);
    savedWin = MmioR32(Hw, GCL_WINDOW);
    if (GclPraminValid(savedWin)) {
        (void)GclBar1UpdateRoot(Hw, Hw->Bar1RootPa, Hw->Bar1SavedRoot, blkReg);
        MmioW32(Hw, GCL_WINDOW, savedWin);
        (void)MmioR32(Hw, GCL_WINDOW);
    }
}

BOOLEAN GclBar1SlideWindow(_Inout_ GCL_HW_CTX *Hw, _In_ ULONGLONG TargetPa, _In_ ULONGLONG Length)
{
    u64 newBase = 0ULL, i;
    u32 savedWin, slideRes;
    GCL_BAR1_REBIND_SEQ seq;
    u32 invCmd, invPdb, invUpper;
    BOOLEAN writePdb;
    ULONG polls;

    if (!Hw || !Hw->HwReady || !Hw->Bar1WindowActive || !Hw->Bar1Pd0Pa || !Hw->Bar1MappedBytes) return FALSE;
    slideRes = gcl_bar1_slide_base(Hw->Bar1MappedBasePa, Hw->Bar1MappedBytes, Hw->VramFreeLimit, TargetPa, Length, &newBase);
    if (slideRes == 1U) return TRUE;
    if (slideRes == 0U) return FALSE;

    ExAcquireFastMutex(&Hw->SubmitLock);
    if (!Hw->Bar1WindowActive) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return FALSE;
    }
    slideRes = gcl_bar1_slide_base(Hw->Bar1MappedBasePa, Hw->Bar1MappedBytes, Hw->VramFreeLimit, TargetPa, Length, &newBase);
    if (slideRes == 1U) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return TRUE;
    }
    if (slideRes == 0U) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return FALSE;
    }

    savedWin = MmioR32(Hw, GCL_WINDOW);
    if (!GclPraminValid(savedWin)) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return FALSE;
    }

    for (i = 0; i < (Hw->Bar1MappedBytes >> 21); i++) {
        u64 pte = gcl_mmu_bar1_pte_vid(newBase + (i << 21));
        u64 slotOff = gcl_bar1_pd0_slot_offset(i);
        GclBar1PraminW64(Hw, Hw->Bar1Pd0Pa + slotOff, pte);
    }
    (void)GclPraminFlush(Hw);

    RtlZeroMemory(&seq, sizeof(seq));
    if (gcl_bar1_rebind_seq(Hw->Boot0, MmioR32(Hw, 0x00b80f40U), Hw->VramBytes, Hw->Bar1RootPa, &seq)) {
        invCmd = seq.InvCmd;
        invPdb = seq.InvPdb;
        invUpper = seq.InvUpper;
        writePdb = (seq.WritePdbRegs != 0U);
    } else {
        invCmd = gcl_bar1_inv_cmd(Hw->Boot0);
        writePdb = (invCmd != 0x80000003U);
        invPdb = (u32)(((Hw->Bar1RootPa >> 12) & 0x0fffffffULL) << 4);
        invUpper = (u32)((Hw->Bar1RootPa >> 40) & 0xfffffULL);
    }
    for (polls = 0; polls < 40000U; polls++) {
        if ((MmioR32(Hw, GCL_INV_CMD) & 0x80000000U) == 0U) break;
        YieldProcessor();
    }
    KeMemoryBarrier();
    if (writePdb) {
        MmioW32(Hw, GCL_INV_PDB, invPdb);
        MmioW32(Hw, GCL_INV_UPPER, invUpper);
    }
    MmioW32(Hw, GCL_INV_CMD, invCmd);
    for (polls = 0; polls < 40000U; polls++) {
        if ((MmioR32(Hw, GCL_INV_CMD) & 0x80000000U) == 0U) break;
        YieldProcessor();
    }
    KeMemoryBarrier();

    MmioW32(Hw, GCL_WINDOW, savedWin);
    (void)MmioR32(Hw, GCL_WINDOW);
    Hw->Bar1MappedBasePa = newBase;
    ExReleaseFastMutex(&Hw->SubmitLock);
    return TRUE;
}

int GclWinGrEvent(void *p, u32 phase, u32 runlist)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)p;
    if (phase == 5) {
        Hw->GrFreed = 1;
        return GclGrBootstrap(Hw, TRUE);
    }
    if (phase == 18) { Hw->VmWords[43] = runlist; return 0; }
    if (phase == 19) { Hw->VmWords[44] = runlist; return 0; }
        if (phase == 23) {
        Hw->NvdecRunlist = runlist & 0xffU;
        Hw->NvdecInst = (runlist >> 8) & 0xffU;
        Hw->NvdecClass = (runlist >> 16) & 0xffffU;
        Hw->NvdecReady = TRUE;
        return 0;
    }
    if (phase == 24) {
        Hw->NvdecDb = runlist;
        return 0;
    }
    if (phase == 25) {
        Hw->NvencRunlist = runlist & 0xffU;
        Hw->NvencInst = (runlist >> 8) & 0xffU;
        Hw->NvencClass = (runlist >> 16) & 0xffffU;
        Hw->NvencReady = TRUE;
        return 0;
    }
    if (phase == 26) {
        Hw->NvencDb = runlist;
        return 0;
    }
    if (phase == 20) {
        Hw->Ce2Runlist = runlist & 0xffU;
        Hw->Ce2EngineIdx = (runlist >> 8) & 0xffU;
        Hw->Ce2Chid = (runlist >> 16) & 0xffffU;
        Hw->Ce2UserdPa = Hw->ApAddr[1] + 8192ULL;
        Hw->Ce2Put = 0U;
        Hw->Ce2NextTag = 0U;
        Hw->Ce2PendingTag = 0U;
        Hw->Ce2SyncedOnGrTag = 0U;
    Hw->Ce2Doorbell = 0U;
        Hw->Ce2RingIdx = 0U;
        RtlZeroMemory(Hw->Ce2RingTag, sizeof(Hw->Ce2RingTag));
        if (Hw->KernelSemBuf.Cpu) *(volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380) = 0U;
        Hw->Ce2Ready = TRUE;
        return 0;
    }
    if (phase == 21) { Hw->VmWords[45] = runlist; return 0; }
    if (phase == 22) { Hw->Ce2Doorbell = runlist; return 0; }
    if (phase == 27) {
        Hw->VmWords[46]++;
        Hw->VmWords[47] = runlist;
        return 0;
    }
    if (phase == 28) {
        Hw->VmWords[48]++;
        Hw->VmWords[49] = runlist & 0xffffU;
        Hw->VmWords[50] = (runlist >> 16) & 0xffffU;
        return 0;
    }
    if (phase >= 30 && phase <= 42) {
        Hw->VmWords[51 + (phase - 30)] = runlist;
        return 0;
    }
    if (phase == 29) {
        PVOID events[2] = { &Hw->WorkEvent, &Hw->StopEvent };
        LARGE_INTEGER to;
        NTSTATUS wst;
        to.QuadPart = -2000000LL; /* 200 ms idle poll for GSP-RM async event drain */
        wst = KeWaitForMultipleObjects(2, events, WaitAny, Executive, KernelMode, FALSE, &to, NULL);
        if (wst == STATUS_WAIT_1 || Hw->StopRequested) {
            Hw->HwReady = FALSE;
            GclBar1RestoreWindow(Hw);
            if (InterlockedCompareExchange(&Hw->RmPending, 0, 1) == 1) {
                Hw->RmRc = -19;
                Hw->RmNvStatus = 0U;
                Hw->RmOutLen = 0U;
                KeSetEvent(&Hw->RmDoneEvent, IO_NO_INCREMENT, FALSE);
            }
            return 0;
        }
        if (Hw->HasPendingWork) {
            Hw->PendingRc = GclExecutePendingKernel(Hw);
            Hw->HasPendingWork = FALSE;
            KeSetEvent(&Hw->DoneEvent, IO_NO_INCREMENT, FALSE);
        }
        return 2; /* Re-drain GSP-RM MSG queue and continue waiting */
    }
    if (phase == 10) {
        int rc;
        Hw->GrEnabled = TRUE;
        Hw->Runlist = runlist;
        rc = GclInstallUserVaspace(Hw);
        if (rc != 0) return rc;
        GclBar1SetupWindow(Hw);
        Hw->HwReady = TRUE;
        KeSetEvent(&Hw->ReadyEvent, IO_NO_INCREMENT, FALSE);
        return 0; /* Enter Rust drain + phase 29 wait loop */
    }
    if (phase == 17) {
        Hw->CeIndex = runlist;
        Hw->CeReady = TRUE;
        return 0;
    }
    if (phase == 13) {
        Hw->GrDisabled = TRUE;
        Hw->GrFreed = 2;
        return 0;
    }
    return -5;
}

/* ===== Worker thread: full GA102 FWSEC -> Booter -> GSP -> GR boot ===== */

static VOID GclHwWorkerThread(_In_ PVOID Context)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)Context;
    u64 bounds[2] = {0, 0};
    u32 mb, fuse, vga = 0;
    u32 i;
    int rc = -19;
    size_t off;
    u32 rxPage = 0, chunkIdx;
    u32 action = 4;

    Hw->Boot0 = MmioR32(Hw, 0x0);
    Hw->ComputeClass = GclComputeClassForBoot0(Hw->Boot0);
    Hw->CopyClass = GclCopyClassForBoot0(Hw->Boot0);
    GclPciFlr(Hw);
    mb = MmioR32(Hw, 0x1183a4U);
    fuse = MmioR32(Hw, 0x820c04U);
    if (!(fuse & 1U)) vga = MmioR32(Hw, 0x625f04U);
    if (!gcl_ga102_bounds(mb, fuse, vga, bounds)) goto fail;
    Hw->VramBytes = bounds[0];
    if (!Hw->BoardId) Hw->BoardId = 0x220410deU;

    Hw->Bios = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, 1048576ULL, 'sBoG');
    if (!Hw->Bios) goto fail;
    for (i = 0; i < 1048576U / 4U; i++) {
        ((u32 *)Hw->Bios)[i] = MmioR32(Hw, 0x300000U + i * 4U);
    }

    if (!GclLoadFile(L"\\??\\E:\\gpu-compute-lab\\win\\gcl_kmdf\\fw\\gsp-535.113.01.bin", &Hw->FwGsp, &Hw->FwGspLen)) goto fail;
    if (!GclLoadFile(L"\\??\\E:\\gpu-compute-lab\\win\\gcl_kmdf\\fw\\bootloader-535.113.01.bin", &Hw->FwLoader, &Hw->FwLoaderLen)) goto fail;
    if (!GclLoadFile(L"\\??\\E:\\gpu-compute-lab\\win\\gcl_kmdf\\fw\\booter_load-535.113.01.bin", &Hw->FwBooter[0], &Hw->FwBooterLen[0])) goto fail;
    if (!GclLoadFile(L"\\??\\E:\\gpu-compute-lab\\win\\gcl_kmdf\\fw\\booter_unload-535.113.01.bin", &Hw->FwBooter[1], &Hw->FwBooterLen[1])) goto fail;

    Hw->BootStage = 1;
    rc = gcl_ga102_rom(Hw->Bios, 1048576ULL, Hw->BoardId, Hw->RomInfo);
    if (rc != 0) goto fail;
    Hw->BootStage = 2;
    rc = gcl_fwsec_info(Hw->Bios, 1048576ULL, Hw->BoardId, Hw->Meta);
    if (rc != 0) goto fail;
    Hw->Sec2Rev = MmioR32(Hw, 0x824148U);
    Hw->FwsecRev = MmioR32(Hw, Hw->Meta[0]);

    Hw->WprReq = (GCL_WPR_REQUEST *)ExAllocatePool2(POOL_FLAG_NON_PAGED, sizeof(GCL_WPR_REQUEST), 'wRpW');
    Hw->RxWs = (GCL_RADIX_WORKSPACE *)ExAllocatePool2(POOL_FLAG_NON_PAGED, sizeof(GCL_RADIX_WORKSPACE), 'wRxG');
    Hw->Sec2[0] = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, 58880, 's2G0');
    Hw->Sec2[1] = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, 38656, 's2G1');
    Hw->FwPairLen = (SIZE_T)Hw->Meta[10] * 2U;
    Hw->FwPair = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, Hw->FwPairLen, 'wFpG');
    Hw->WorkCpu = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, GCL_LIVE_WORK, 'wLkG');
    Hw->LeafCpu = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, GCL_PG, 'fLkG');
    Hw->TmpCpu = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, GCL_TEMP_LEN, 'tMpG');
    Hw->RmReqBuf = (PUCHAR)ExAllocatePool2(POOL_FLAG_NON_PAGED, 24U + GCL6_RM_MAX_PARAMS, 'mRmG');
    if (!Hw->WprReq || !Hw->RxWs || !Hw->Sec2[0] || !Hw->Sec2[1] || !Hw->FwPair ||
        !Hw->WorkCpu || !Hw->LeafCpu || !Hw->TmpCpu || !Hw->RmReqBuf) goto fail;

    Hw->BootStage = 3;
    rc = gcl_ga102_sec2_prepare(1, Hw->FwBooter[0], Hw->FwBooterLen[0], Hw->Sec2Rev, Hw->Sec2[0], 58880, Hw->Desc[0]);
    if (rc != 0) goto fail;
    Hw->BootStage = 4;
    rc = gcl_ga102_sec2_prepare(2, Hw->FwBooter[1], Hw->FwBooterLen[1], Hw->Sec2Rev, Hw->Sec2[1], 38656, Hw->Desc[1]);
    if (rc != 0) goto fail;

    Hw->Mask = (1ULL << 40) - 1ULL;
    if (!GclAllocDma(Hw, GCL_LIB_LEN, &Hw->LibBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_BOOT_LEN, &Hw->BootBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->FlushBuf)) goto fail;
    if (!GclAllocDma(Hw, Hw->Meta[10], &Hw->FrtsBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->RootBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_GR_IMAGE, &Hw->ImageBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_GR_TABLES, &Hw->GrBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->ChannelBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->Ce2RingBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->NvdecRingBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->NvencRingBuf)) goto fail;
    if (!GclAllocDma(Hw, 131072ULL, &Hw->MethodBuf)) goto fail;
    if (!GclAllocDma(Hw, 58880, &Hw->CopyBuf[0])) goto fail;
    if (!GclAllocDma(Hw, 38656, &Hw->CopyBuf[1])) goto fail;
    if (!GclAllocDma(Hw, Hw->Meta[10], &Hw->CopyBuf[2])) goto fail;
    if (!GclAllocDma(Hw, GCL_CODE_MAX_BYTES, &Hw->KernelCodeBuf)) goto fail;
    if (!GclAllocDma(Hw, (SIZE_T)GCL_BATCH_SLOTS * GCL_CB_SLOT_BYTES, &Hw->KernelCbBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_CB2_MAX_BYTES, &Hw->KernelCb2Buf)) goto fail;
    if (!GclAllocDma(Hw, GCL_CB3_MAX_BYTES, &Hw->KernelCb3Buf)) goto fail;
    if (!GclAllocDma(Hw, GCL_CB4_MAX_BYTES, &Hw->KernelCb4Buf)) goto fail;
    if (!GclAllocDma(Hw, GCL_TEX_POOL_PAGES * GCL_PG, &Hw->TexPoolBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->CtrlExtPde0)) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->CtrlExtPts[0])) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->CtrlExtPts[1])) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->CtrlExtPts[2])) goto fail;
    /* Only chunk 0 (2 MiB) is needed in sysmem as the staging buffer when VRAM CodeArenaVidPa is active. */
    if (GclAllocDma(Hw, GCL_CODE_ARENA_CHUNK_BYTES, &Hw->CodeArenaBuf[0])) {
        if (!GclAllocDma(Hw, GCL_PG, &Hw->CodeArenaPts[0])) { GclFreeDma(&Hw->CodeArenaBuf[0]); }
    }
    if (!GclAllocDma(Hw, GCL_PG, &Hw->CodeArenaStagePt)) goto fail;
    if (!GclAllocDma(Hw, (SIZE_T)GCL_BATCH_SLOTS * GCL_PG, &Hw->KernelQmdBuf)) goto fail;
    if (!GclAllocDma(Hw, (SIZE_T)GCL_BATCH_SLOTS * GCL_PG, &Hw->KernelPushBuf)) goto fail;
    if (!GclAllocDma(Hw, GCL_PG, &Hw->KernelSemBuf)) goto fail;
    /* Remove unused 16 MiB StagingCpu allocation (zero-copy MDL DMA maps user pages directly into PT[1..8]) */
    for (i = 0; i <= GCL_STAGING_PT_COUNT; i++) {
        if (!GclAllocDma(Hw, GCL_PG, &Hw->UserPts[i])) goto fail;
    }

    /* 37 x 1 MiB DMA chunks = 9472 x 4 KiB pages (>= GCL_RX_TOTAL = 9309) */
    for (chunkIdx = 0; chunkIdx < 37U && rxPage < GCL_RX_TOTAL; chunkIdx++) {
        u32 p;
        if (!GclAllocDma(Hw, 1048576ULL, &Hw->RxChunks[chunkIdx])) goto fail;
        Hw->RxChunkCount++;
        for (p = 0; p < 256U && rxPage < GCL_RX_TOTAL; p++) {
            Hw->RxWs->Dma[rxPage++] = Hw->RxChunks[chunkIdx].Pa + (u64)p * GCL_PG;
        }
    }

    Hw->BootStage = 6;
    off = gcl_ga10x_radix(Hw->FwGsp, Hw->FwGspLen, Hw->RxWs, sizeof(*Hw->RxWs), Hw->Mask);
    if (!off) { rc = -22; goto fail; }

    Hw->WprReq->Fb = bounds[0];
    Hw->WprReq->VgaStart = bounds[1];
    Hw->WprReq->Staging = Hw->BootBuf.Pa;
    Hw->WprReq->Mask = Hw->Mask;
    Hw->BootStage = 7;
    Hw->First = gcl_ga10x_wpr(Hw->RxWs, Hw->WprReq, Hw->FwLoader, Hw->FwLoaderLen);
    if (!Hw->First || Hw->First >= Hw->WprReq->VgaStart) { rc = -34; goto fail; }

    Hw->BootStage = 8;
    rc = gcl_fwsec_plan(Hw->RomInfo, Hw->WprReq->Metadata, Hw->FwsecPlan, 1);
    if (rc != 0) goto fail;
    Hw->BootStage = 5;
    rc = gcl_fwsec_images(Hw->Bios, 1048576ULL, Hw->BoardId, Hw->WprReq->Metadata, Hw->FwsecRev, Hw->FwPair, Hw->FwPairLen, Hw->Meta, 1);
    if (rc != 0) goto fail;

    /* Populate RX_TABLES + RX_IMAGE DMA pages */
    rxPage = 0;
    for (chunkIdx = 0; chunkIdx < Hw->RxChunkCount && rxPage < GCL_RX_TOTAL; chunkIdx++) {
        u32 p;
        for (p = 0; p < 256U && rxPage < GCL_RX_TOTAL; p++) {
            PUCHAR dst = Hw->RxChunks[chunkIdx].Cpu + (size_t)p * GCL_PG;
            if (rxPage < GCL_RX_TABLES) {
                RtlCopyMemory(dst, Hw->RxWs->Tables[rxPage], GCL_PG);
            } else {
                RtlCopyMemory(dst, Hw->FwGsp + off + (size_t)(rxPage - GCL_RX_TABLES) * GCL_PG, GCL_PG);
            }
            rxPage++;
        }
    }

    RtlCopyMemory(Hw->BootBuf.Cpu, Hw->FwLoader + 108, 5 * GCL_PG);
    RtlCopyMemory(Hw->BootBuf.Cpu + 5 * GCL_PG, Hw->FwGsp + Hw->RxWs->Signature, GCL_PG);
    RtlCopyMemory(Hw->BootBuf.Cpu + 6 * GCL_PG, Hw->WprReq->Metadata, GCL_PG);

    Hw->Params[0] = Hw->Bar0Pa;
    Hw->Params[1] = Hw->Bar1Pa;
    Hw->Params[2] = Hw->Bar3Pa;
    Hw->Params[3] = Hw->PciBdf;
    Hw->Params[4] = 0x00007ffffffff000ULL;

    Hw->BootStage = 9;
    rc = gcl_gsp_init(Hw->LibBuf.Cpu, GCL_LIB_LEN, Hw->LibBuf.Pa, Hw->Mask);
    if (rc != 0) goto fail;
    Hw->BootStage = 10;
    rc = gcl_gsp_host_prefix(Hw->LibBuf.Cpu, GCL_LIB_LEN, Hw->LibBuf.Pa, Hw->Mask,
                             Hw->Params, Hw->TmpCpu, GCL_TEMP_LEN, Hw->WprReq->Fb, Hw->First, 1);
    if (rc != 0) goto fail;

    RtlCopyMemory(Hw->FrtsBuf.Cpu, Hw->FwPair, Hw->Meta[10]);
    RtlCopyMemory(Hw->CopyBuf[0].Cpu, Hw->Sec2[0], 58880);
    RtlCopyMemory(Hw->CopyBuf[1].Cpu, Hw->Sec2[1], 38656);
    RtlCopyMemory(Hw->CopyBuf[2].Cpu, Hw->FwPair + Hw->Meta[10], Hw->Meta[10]);

    Hw->Dma[0] = Hw->CopyBuf[0].Pa;
    Hw->Dma[1] = Hw->CopyBuf[1].Pa;
    Hw->Dma[2] = Hw->CopyBuf[2].Pa;
    Hw->Dma[3] = Hw->BootBuf.Pa + 6ULL * GCL_PG;
    Hw->Dma[4] = Hw->WprReq->Metadata[14];
    Hw->Dma[5] = Hw->WprReq->Metadata[21];
    Hw->Dma[6] = Hw->LibBuf.Pa;
    Hw->Dma[7] = *(const u32 *)(Hw->FwLoader + 52);

    RtlCopyMemory(Hw->Args, Hw->Params, sizeof(Hw->Params));
    Hw->Args[5] = Hw->WprReq->Fb;
    Hw->Args[6] = Hw->First;
    Hw->Args[7] = Hw->LibBuf.Pa;
    Hw->Args[8] = Hw->Mask;
    Hw->Args[9] = Hw->Dma[3];
    Hw->Args[10] = 1ULL;
    Hw->Tag = 0x12345678U;

    /* Bind PFB sysmem flush page */
    Hw->Installed = TRUE;
    MmioW32(Hw, GCL_FLUSH_HI, (u32)(Hw->FlushBuf.Pa >> 40));
    MmioW32(Hw, GCL_FLUSH_LO, (u32)(Hw->FlushBuf.Pa >> 8));
    KeMemoryBarrier();

    /* Step 1: FWSEC -> WPR2 */
    Hw->BootStage = 11;
    {
        u32 fstats[16] = {0};
        rc = gcl_ga102_falcon(Hw, Hw->Boot0, Hw->Meta, Hw->FrtsBuf.Pa, 3U, fstats);
        RtlCopyMemory(Hw->StartStats, fstats, sizeof(fstats));
    }
    if (Hw->Master) GclWinEngineMaster(Hw, FALSE);
    if (rc != 0) goto fail;

    /* Step 2: GSP-RM live boot + GR channel + work loop inside GclWinGrEvent(10) */
    RtlZeroMemory(Hw->StartStats, sizeof(Hw->StartStats));
    Hw->BootStage = 12;
    rc = gcl_gsp_live(Hw, Hw->LibBuf.Cpu, GCL_LIB_LEN, Hw->Args, Hw->WorkCpu, GCL_LIVE_WORK, Hw->Rpc);
    Hw->SeqDiag[0] = MmioR32(Hw, 0x110040U);
    Hw->SeqDiag[1] = MmioR32(Hw, 0x110044U);
    Hw->SeqDiag[2] = MmioR32(Hw, 0x111388U);
    Hw->SeqDiag[3] = MmioR32(Hw, 0x110100U);
    if (Hw->Launched) {
        action = (rc != 0) ? ((Hw->Rpc[4] && Hw->Rpc[2]) ? 5U : 3U) : 2U;
    }
    gcl_ga102_booter(Hw, Hw->Boot0, Hw->Meta, (const u32 (*)[8])Hw->Desc, Hw->Dma, action, Hw->StopStats);
    if (Hw->Master) GclWinEngineMaster(Hw, FALSE);
    if (MmioR32(Hw, 0x1fa828U) != 0) GclPciFlr(Hw);

    Hw->LastRc = rc;
    KeSetEvent(&Hw->ReadyEvent, IO_NO_INCREMENT, FALSE);
    PsTerminateSystemThread(STATUS_SUCCESS);
    return;

fail:
    if (Hw->Master) GclWinEngineMaster(Hw, FALSE);
    if (Hw->Bar0 && MmioR32(Hw, 0x1fa828U) != 0) GclPciFlr(Hw);
    Hw->LastRc = rc;
    Hw->HwFailed = TRUE;
    KeSetEvent(&Hw->ReadyEvent, IO_NO_INCREMENT, FALSE);
    PsTerminateSystemThread(STATUS_UNSUCCESSFUL);
}

NTSTATUS GclHwStart(_Inout_ GCL_HW_CTX *Hw)
{
    HANDLE th = NULL;
    NTSTATUS st;

    if (Hw->BootStarted) return STATUS_SUCCESS;
    Hw->BootStarted = TRUE;
    Hw->StagingCursor = GCL_STAGING_PT_COUNT * 512U;
    Hw->LastCodeVa = 0ULL;
    KeInitializeEvent(&Hw->ReadyEvent, NotificationEvent, FALSE);
    KeInitializeEvent(&Hw->WorkEvent, SynchronizationEvent, FALSE);
    KeInitializeEvent(&Hw->DoneEvent, SynchronizationEvent, FALSE);
    KeInitializeEvent(&Hw->StopEvent, NotificationEvent, FALSE);
    KeInitializeEvent(&Hw->RmDoneEvent, SynchronizationEvent, FALSE);
    ExInitializeFastMutex(&Hw->SubmitLock);

    st = PsCreateSystemThread(&th, THREAD_ALL_ACCESS, NULL, NULL, NULL, GclHwWorkerThread, Hw);
    if (!NT_SUCCESS(st)) {
        Hw->BootStarted = FALSE;
        return st;
    }
    ObReferenceObjectByHandle(th, THREAD_ALL_ACCESS, NULL, KernelMode, (PVOID *)&Hw->WorkerThread, NULL);
    ZwClose(th);
    return STATUS_SUCCESS;
}

NTSTATUS GclHwWaitReady(_Inout_ GCL_HW_CTX *Hw, _In_ ULONG TimeoutMs)
{
    LARGE_INTEGER to;
    NTSTATUS st;
    if (!Hw->BootStarted) {
        st = GclHwStart(Hw);
        if (!NT_SUCCESS(st)) return st;
    }
    to.QuadPart = -10000LL * (LONGLONG)TimeoutMs;
    st = KeWaitForSingleObject(&Hw->ReadyEvent, Executive, KernelMode, FALSE, &to);
    if (st == STATUS_TIMEOUT) return STATUS_IO_TIMEOUT;
    return Hw->HwReady ? STATUS_SUCCESS : STATUS_UNSUCCESSFUL;
}

static NTSTATUS GclHwMapPagesInternal(
    _Inout_ GCL_HW_CTX *Hw,
    _In_opt_ const ULONGLONG *PagePas,
    _In_ ULONGLONG VidBasePa,
    _In_ ULONG PageCount,
    _Out_ ULONGLONG *GpuVaOut)
{
    ULONG i, startPage = 0;
    u64 *pde0 = (u64 *)(Hw->ImageBuf.Cpu + 3U * GCL_PG);

    if (!PageCount || !GpuVaOut || (!PagePas && !VidBasePa)) return STATUS_INVALID_PARAMETER;

    ExAcquireFastMutex(&Hw->SubmitLock);
    if (!Hw->HwReady) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return STATUS_DEVICE_NOT_READY;
    }

    /* Lowest-address first-fit scan over free VA spans (prevents fragmentation, reuses freed low VA) */
    if (!gcl_rs_va_span_alloc(Hw->FreeSpans, GCL_MAX_VA_SPANS, PageCount, &startPage)) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    /* Ensure all required PT pages are lazily allocated at PASSIVE_LEVEL before writing PDE0/PTEs */
    {
        ULONG firstPt = startPage / 512U;
        ULONG lastPt = (startPage + PageCount - 1U) / 512U;
        ULONG p;
        if (lastPt >= GCL_MAX_USER_PTS) {
            gcl_rs_va_span_return_coalesced(Hw->FreeSpans, GCL_MAX_VA_SPANS, startPage, PageCount);
            ExReleaseFastMutex(&Hw->SubmitLock);
            return STATUS_INSUFFICIENT_RESOURCES;
        }
        ExReleaseFastMutex(&Hw->SubmitLock);
        for (p = firstPt; p <= lastPt; p++) {
            if (!Hw->UserPts[p].Cpu) {
                GCL_DMA_BUF newPt;
                if (!GclAllocDma(Hw, GCL_PG, &newPt)) {
                    ExAcquireFastMutex(&Hw->SubmitLock);
                    gcl_rs_va_span_return_coalesced(Hw->FreeSpans, GCL_MAX_VA_SPANS, startPage, PageCount);
                    ExReleaseFastMutex(&Hw->SubmitLock);
                    return STATUS_INSUFFICIENT_RESOURCES;
                }
                ExAcquireFastMutex(&Hw->SubmitLock);
                if (!Hw->UserPts[p].Cpu) {
                    Hw->UserPts[p] = newPt;
                    pde0[(2U + p) * 2U + 1U] = GclMakePdeSys(Hw->UserPts[p].Pa);
                } else {
                    GclFreeDma(&newPt);
                }
                ExReleaseFastMutex(&Hw->SubmitLock);
            }
        }
        ExAcquireFastMutex(&Hw->SubmitLock);
    }
    for (i = 0; i < PageCount; i++) {
        ULONG slot = startPage + i;
        ULONG ptIdx = slot / 512U;
        if (ptIdx >= GCL_MAX_USER_PTS || !Hw->UserPts[ptIdx].Cpu) {
            ExReleaseFastMutex(&Hw->SubmitLock);
            return STATUS_INSUFFICIENT_RESOURCES;
        }
        ((u64 *)Hw->UserPts[ptIdx].Cpu)[slot % 512U] =
            PagePas ? GclMakePteSys(PagePas[i]) : GclMakePteVid(VidBasePa + (ULONGLONG)i * GCL_PG);
    }
    Hw->TotalMappedPages += PageCount;
    Hw->DataDirty = TRUE;
    KeMemoryBarrier();
    GclTlbInvalidate(Hw);
    Hw->TlbDirty = FALSE;
    GclPublishUmState(Hw);
    ExReleaseFastMutex(&Hw->SubmitLock);
    *GpuVaOut = GCL_USER_VA_BASE + (ULONGLONG)startPage * GCL_PG;
    return STATUS_SUCCESS;
}

NTSTATUS GclHwMapPages(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_(PageCount) const ULONGLONG *PagePas,
    _In_ ULONG PageCount,
    _Out_ ULONGLONG *GpuVaOut)
{
    return GclHwMapPagesInternal(Hw, PagePas, 0ULL, PageCount, GpuVaOut);
}

static VOID GclFillSplitPt(_Out_writes_(512) u64 *Pt, _In_ u64 LeafPte);
static NTSTATUS GclSplitBigLeafPt(_Inout_ GCL_HW_CTX *Hw, _In_ ULONG p1, _In_ ULONG p0);

static NTSTATUS GclHwMapBigContig(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG VidBasePa,
    _In_ ULONG PageCount,
    _In_ BOOLEAN IsSysBar1,
    _Out_ ULONGLONG *GpuVaOut)
{
    ULONGLONG startPage = 0;
    ULONG i;
    u64 *pde1 = (u64 *)(Hw->ImageBuf.Cpu + 2U * GCL_PG);

    ExAcquireFastMutex(&Hw->SubmitLock);
    if (!gcl_rs_span_alloc(Hw->BigVaSpans, GCL_MAX_VA_SPANS, (u64)PageCount, 512ULL, 1U, &startPage)) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return STATUS_INSUFFICIENT_RESOURCES;
    }
    ExReleaseFastMutex(&Hw->SubmitLock);

    /* Lazily allocate PDE0 (and 4K PTs ONLY for non-2M-huge slots) at PASSIVE_LEVEL */
    {
        ULONGLONG endPage = startPage + PageCount;
        ULONGLONG firstPtAbs = startPage / 512ULL;
        ULONGLONG lastPtAbs = (endPage - 1ULL) / 512ULL;
        ULONGLONG ptAbs;
        GCL_DMA_BUF *freePts = NULL;
        ULONG nFreePts = 0U, fi;
        NTSTATUS prepStatus = STATUS_SUCCESS;
        for (ptAbs = firstPtAbs; ptAbs <= lastPtAbs; ptAbs++) {
            ULONG p1 = (ULONG)(ptAbs / 256ULL);
            ULONG p0 = (ULONG)(ptAbs % 256ULL);
            ULONGLONG ptStart = ptAbs * 512ULL;
            ULONGLONG ptEnd = ptStart + 512ULL;
            BOOLEAN full2M = (ptStart >= startPage && ptEnd <= endPage &&
                              (((VidBasePa + (ptStart - startPage) * GCL_PG) & 0x1FFFFFULL) == 0ULL));
            if (p1 >= GCL_BIG_PDE1_COUNT) { prepStatus = STATUS_INSUFFICIENT_RESOURCES; break; }
            if (!Hw->BigPde0[p1].Cpu) {
                GCL_DMA_BUF newPde0;
                GCL_DMA_BUF *ptArr = (GCL_DMA_BUF *)ExAllocatePool2(
                    POOL_FLAG_NON_PAGED, 256ULL * sizeof(GCL_DMA_BUF), 'tPgB');
                if (!ptArr) { prepStatus = STATUS_INSUFFICIENT_RESOURCES; break; }
                if (!GclAllocDma(Hw, GCL_PG, &newPde0)) {
                    ExFreePoolWithTag(ptArr, 'tPgB');
                    prepStatus = STATUS_INSUFFICIENT_RESOURCES;
                    break;
                }
                ExAcquireFastMutex(&Hw->SubmitLock);
                if (!Hw->BigPde0[p1].Cpu) {
                    Hw->BigPde0[p1] = newPde0;
                    Hw->BigPts[p1] = ptArr;
                    pde1[GCL_BIG_PDE1_START + p1] = GclMakePdeSys(newPde0.Pa);
                    newPde0.Handle = NULL;
                    ptArr = NULL;
                }
                ExReleaseFastMutex(&Hw->SubmitLock);
                if (newPde0.Handle) GclFreeDma(&newPde0);
                if (ptArr) ExFreePoolWithTag(ptArr, 'tPgB');
            }
            if (full2M && Hw->BigPts[p1] && Hw->BigPts[p1][p0].Cpu) {
                if (!freePts) {
                    freePts = (GCL_DMA_BUF *)ExAllocatePool2(
                        POOL_FLAG_NON_PAGED, 32U * sizeof(GCL_DMA_BUF), 'fPtG');
                    if (!freePts) { prepStatus = STATUS_INSUFFICIENT_RESOURCES; break; }
                }
                if (nFreePts == 32U) {
                    GclHwWaitPending(Hw);
                    ExAcquireFastMutex(&Hw->SubmitLock);
                    KeMemoryBarrier();
                    GclTlbInvalidate(Hw);
                    ExReleaseFastMutex(&Hw->SubmitLock);
                    for (fi = 0U; fi < nFreePts; fi++) GclFreeDma(&freePts[fi]);
                    nFreePts = 0U;
                }
                ExAcquireFastMutex(&Hw->SubmitLock);
                if (Hw->BigPts[p1] && Hw->BigPts[p1][p0].Cpu) {
                    ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 1U] = 0ULL;
                    freePts[nFreePts++] = Hw->BigPts[p1][p0];
                    RtlZeroMemory(&Hw->BigPts[p1][p0], sizeof(GCL_DMA_BUF));
                    Hw->TlbDirty = TRUE;
                }
                ExReleaseFastMutex(&Hw->SubmitLock);
            } else if (!full2M && !Hw->BigPts[p1][p0].Cpu) {
                NTSTATUS sst = GclSplitBigLeafPt(Hw, p1, p0);
                if (!NT_SUCCESS(sst)) { prepStatus = sst; break; }
                if (!Hw->BigPts[p1][p0].Cpu) {
                    GCL_DMA_BUF newPt;
                    if (!GclAllocDma(Hw, GCL_PG, &newPt)) { prepStatus = STATUS_INSUFFICIENT_RESOURCES; break; }
                    ExAcquireFastMutex(&Hw->SubmitLock);
                    if (!Hw->BigPts[p1][p0].Cpu) {
                        u64 *pde0 = (u64 *)Hw->BigPde0[p1].Cpu;
                        u64 leafPte = pde0[p0 * 2U + 0U];
                        if ((leafPte & 1ULL) != 0ULL) {
                            GclFillSplitPt((u64 *)newPt.Cpu, leafPte);
                            KeMemoryBarrier();
                        }
                        Hw->BigPts[p1][p0] = newPt;
                        pde0[p0 * 2U + 0U] = 0ULL;
                        pde0[p0 * 2U + 1U] = GclMakePdeSys(newPt.Pa);
                        newPt.Handle = NULL;
                    }
                    ExReleaseFastMutex(&Hw->SubmitLock);
                    if (newPt.Handle) GclFreeDma(&newPt);
                }
            }
        }
        if (nFreePts > 0U) {
            GclHwWaitPending(Hw);
            ExAcquireFastMutex(&Hw->SubmitLock);
            KeMemoryBarrier();
            GclTlbInvalidate(Hw);
            ExReleaseFastMutex(&Hw->SubmitLock);
            for (fi = 0U; fi < nFreePts; fi++) GclFreeDma(&freePts[fi]);
        }
        if (freePts) ExFreePoolWithTag(freePts, 'fPtG');
        if (!NT_SUCCESS(prepStatus)) return prepStatus;
    }

    GclHwWaitPending(Hw);
    ExAcquireFastMutex(&Hw->SubmitLock);
    for (i = 0; i < PageCount; ) {
        ULONGLONG slot = startPage + i;
        ULONGLONG ptAbs = slot / 512ULL;
        ULONG p1 = (ULONG)(ptAbs / 256ULL);
        ULONG p0 = (ULONG)(ptAbs % 256ULL);
        ULONGLONG pa = VidBasePa + (ULONGLONG)i * GCL_PG;
        if ((slot & 511ULL) == 0ULL && (PageCount - i) >= 512U &&
            (pa & 0x1FFFFFULL) == 0ULL && !Hw->BigPts[p1][p0].Cpu) {
            /* 2 MiB huge-page leaf in PDE0: 512x GPU TLB coverage, zero 4K PT walks! */
            ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 0U] = IsSysBar1 ? GclMakePteSys(pa) : GclMakePteVid(pa);
            ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 1U] = 0ULL;
            i += 512U;
        } else {
            ((u64 *)Hw->BigPts[p1][p0].Cpu)[(ULONG)(slot % 512ULL)] = IsSysBar1 ? GclMakePteSys(pa) : GclMakePteVid(pa);
            i++;
        }
    }
    Hw->DataDirty = TRUE;
    KeMemoryBarrier();
    GclTlbInvalidate(Hw);
    Hw->TlbDirty = FALSE;
    GclPublishUmState(Hw);
    ExReleaseFastMutex(&Hw->SubmitLock);

    *GpuVaOut = GCL_BIG_VA_BASE + startPage * GCL_PG;
    return STATUS_SUCCESS;
}

static NTSTATUS GclHwMapBigVram(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG VidBasePa,
    _In_ ULONG PageCount,
    _Out_ ULONGLONG *GpuVaOut)
{
    return GclHwMapBigContig(Hw, VidBasePa, PageCount, FALSE, GpuVaOut);
}

static NTSTATUS GclHwMapSysAtVaInternal(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG TargetGpuVa,
    _In_ ULONGLONG PeerBar1Pa,
    _In_ ULONGLONG SizeBytes,
    _In_ BOOLEAN Cached,
    _In_ BOOLEAN DeferTlb)
{
    ULONGLONG pageCount;
    ULONG i;

    if (!Hw || !Hw->HwReady || !TargetGpuVa || !PeerBar1Pa || !SizeBytes) {
        return STATUS_INVALID_PARAMETER;
    }
    if ((TargetGpuVa & (GCL_PG - 1ULL)) != 0ULL || (PeerBar1Pa & (GCL_PG - 1ULL)) != 0ULL) {
        return STATUS_INVALID_PARAMETER;
    }
    pageCount = (SizeBytes + GCL_PG - 1ULL) / GCL_PG;
    if (pageCount == 0ULL || pageCount > GCL_BIG_MAX_PAGES) {
        return STATUS_INVALID_PARAMETER;
    }

    /* Case 1: Remote VA lies in Small UserPts pool */
    if (TargetGpuVa >= GCL_USER_VA_BASE &&
        TargetGpuVa + pageCount * GCL_PG <= GCL_USER_VA_BASE + (ULONGLONG)GCL_MAX_USER_PTS * 512ULL * GCL_PG) {
        ULONG startPage = (ULONG)((TargetGpuVa - GCL_USER_VA_BASE) / GCL_PG);
        ULONG firstPt = startPage / 512U;
        ULONG lastPt = (startPage + (ULONG)pageCount - 1U) / 512U;
        u64 *pde0 = (u64 *)(Hw->ImageBuf.Cpu + 3U * GCL_PG);
        ULONG p;
        for (p = firstPt; p <= lastPt; p++) {
            if (!Hw->UserPts[p].Cpu) {
                GCL_DMA_BUF newPt;
                if (!GclAllocDma(Hw, GCL_PG, &newPt)) return STATUS_INSUFFICIENT_RESOURCES;
                ExAcquireFastMutex(&Hw->SubmitLock);
                if (!Hw->UserPts[p].Cpu) {
                    Hw->UserPts[p] = newPt;
                    pde0[(2U + p) * 2U + 1U] = GclMakePdeSys(Hw->UserPts[p].Pa);
                    newPt.Handle = NULL;
                }
                ExReleaseFastMutex(&Hw->SubmitLock);
                if (newPt.Handle) GclFreeDma(&newPt);
            }
        }
        ExAcquireFastMutex(&Hw->SubmitLock);
        for (i = 0; i < (ULONG)pageCount; i++) {
            ULONG slot = startPage + i;
            ULONG ptIdx = slot / 512U;
            if (ptIdx >= GCL_MAX_USER_PTS || !Hw->UserPts[ptIdx].Cpu) {
                ExReleaseFastMutex(&Hw->SubmitLock);
                return STATUS_INSUFFICIENT_RESOURCES;
            }
            ((u64 *)Hw->UserPts[ptIdx].Cpu)[slot % 512U] = Cached ? GclMakePteSysCached(PeerBar1Pa + (ULONGLONG)i * GCL_PG) : GclMakePteSys(PeerBar1Pa + (ULONGLONG)i * GCL_PG);
        }
        Hw->TlbDirty = TRUE;
        KeMemoryBarrier();
        if (!DeferTlb) {
            GclTlbInvalidate(Hw);
            Hw->TlbDirty = FALSE;
        }
        GclPublishUmState(Hw);
        ExReleaseFastMutex(&Hw->SubmitLock);
        return STATUS_SUCCESS;
    }

    /* Case 2: Remote VA lies in BigVa multi-PDE1 pool */
    if (TargetGpuVa >= GCL_BIG_VA_BASE &&
        TargetGpuVa + pageCount * GCL_PG <= GCL_BIG_VA_BASE + GCL_BIG_MAX_PAGES * GCL_PG) {
        ULONGLONG startPage = (TargetGpuVa - GCL_BIG_VA_BASE) / GCL_PG;
        ULONGLONG endPage = startPage + pageCount;
        ULONGLONG firstPtAbs = startPage / 512ULL;
        ULONGLONG lastPtAbs = (endPage - 1ULL) / 512ULL;
        ULONGLONG ptAbs;
        u64 *pde1 = (u64 *)(Hw->ImageBuf.Cpu + 2U * GCL_PG);

        for (ptAbs = firstPtAbs; ptAbs <= lastPtAbs; ptAbs++) {
            ULONG p1 = (ULONG)(ptAbs / 256ULL);
            ULONG p0 = (ULONG)(ptAbs % 256ULL);
            ULONGLONG ptStart = ptAbs * 512ULL;
            ULONGLONG ptEnd = ptStart + 512ULL;
            BOOLEAN full2M = (ptStart >= startPage && ptEnd <= endPage &&
                              (((PeerBar1Pa + (ptStart - startPage) * GCL_PG) & 0x1FFFFFULL) == 0ULL));
            if (p1 >= GCL_BIG_PDE1_COUNT) return STATUS_INVALID_PARAMETER;
            if (!Hw->BigPde0[p1].Cpu) {
                GCL_DMA_BUF newPde0;
                GCL_DMA_BUF *newArr = (GCL_DMA_BUF *)ExAllocatePool2(POOL_FLAG_NON_PAGED, 256U * sizeof(GCL_DMA_BUF), 'tPgB');
                if (!newArr) return STATUS_INSUFFICIENT_RESOURCES;
                if (!GclAllocDma(Hw, GCL_PG, &newPde0)) {
                    ExFreePoolWithTag(newArr, 'tPgB');
                    return STATUS_INSUFFICIENT_RESOURCES;
                }
                ExAcquireFastMutex(&Hw->SubmitLock);
                if (!Hw->BigPde0[p1].Cpu) {
                    Hw->BigPde0[p1] = newPde0;
                    Hw->BigPts[p1] = newArr;
                    pde1[GCL_BIG_PDE1_START + p1] = GclMakePdeSys(newPde0.Pa);
                    newPde0.Handle = NULL;
                    newArr = NULL;
                }
                ExReleaseFastMutex(&Hw->SubmitLock);
                if (newPde0.Handle) GclFreeDma(&newPde0);
                if (newArr) ExFreePoolWithTag(newArr, 'tPgB');
            }
            if (!full2M && !Hw->BigPts[p1][p0].Cpu) {
                NTSTATUS sst = GclSplitBigLeafPt(Hw, p1, p0);
                if (!NT_SUCCESS(sst)) return sst;
                if (!Hw->BigPts[p1][p0].Cpu) {
                    GCL_DMA_BUF newPt;
                    if (!GclAllocDma(Hw, GCL_PG, &newPt)) return STATUS_INSUFFICIENT_RESOURCES;
                    ExAcquireFastMutex(&Hw->SubmitLock);
                    if (!Hw->BigPts[p1][p0].Cpu) {
                        u64 *pde0 = (u64 *)Hw->BigPde0[p1].Cpu;
                        u64 leafPte = pde0[p0 * 2U + 0U];
                        if ((leafPte & 1ULL) != 0ULL) {
                            GclFillSplitPt((u64 *)newPt.Cpu, leafPte);
                            KeMemoryBarrier();
                        }
                        Hw->BigPts[p1][p0] = newPt;
                        pde0[p0 * 2U + 0U] = 0ULL;
                        pde0[p0 * 2U + 1U] = GclMakePdeSys(newPt.Pa);
                        newPt.Handle = NULL;
                    }
                    ExReleaseFastMutex(&Hw->SubmitLock);
                    if (newPt.Handle) GclFreeDma(&newPt);
                }
            }
        }

        ExAcquireFastMutex(&Hw->SubmitLock);
        for (i = 0; i < (ULONG)pageCount; ) {
            ULONGLONG slot = startPage + i;
            ULONGLONG ptAbsCur = slot / 512ULL;
            ULONG p1 = (ULONG)(ptAbsCur / 256ULL);
            ULONG p0 = (ULONG)(ptAbsCur % 256ULL);
            ULONGLONG pa = PeerBar1Pa + (ULONGLONG)i * GCL_PG;
            if ((slot & 511ULL) == 0ULL && ((ULONG)pageCount - i) >= 512U &&
                (pa & 0x1FFFFFULL) == 0ULL && !Hw->BigPts[p1][p0].Cpu) {
                ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 0U] = Cached ? GclMakePteSysCached(pa) : GclMakePteSys(pa);
                ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 1U] = 0ULL;
                i += 512U;
            } else {
                ((u64 *)Hw->BigPts[p1][p0].Cpu)[(ULONG)(slot % 512ULL)] = Cached ? GclMakePteSysCached(pa) : GclMakePteSys(pa);
                i++;
            }
        }
        Hw->TlbDirty = TRUE;
        KeMemoryBarrier();
        if (!DeferTlb) {
            GclTlbInvalidate(Hw);
            Hw->TlbDirty = FALSE;
        }
        GclPublishUmState(Hw);
        ExReleaseFastMutex(&Hw->SubmitLock);
        return STATUS_SUCCESS;
    }

    return STATUS_INVALID_PARAMETER;
}

NTSTATUS GclHwMapPeerAtVaEx(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG TargetGpuVa,
    _In_ ULONGLONG PeerBar1Pa,
    _In_ ULONGLONG SizeBytes,
    _In_ BOOLEAN DeferTlb)
{
    return GclHwMapSysAtVaInternal(Hw, TargetGpuVa, PeerBar1Pa, SizeBytes, FALSE, DeferTlb);
}

NTSTATUS GclHwMapPeerAtVa(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG TargetGpuVa,
    _In_ ULONGLONG PeerBar1Pa,
    _In_ ULONGLONG SizeBytes)
{
    return GclHwMapSysAtVaInternal(Hw, TargetGpuVa, PeerBar1Pa, SizeBytes, FALSE, FALSE);
}

VOID GclHwUnmapPeerAtVaEx(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG TargetGpuVa,
    _In_ ULONGLONG SizeBytes,
    _In_ BOOLEAN DeferTlb)
{
    ULONGLONG pageCount;
    ULONG i;

    if (!Hw || !Hw->HwReady || !TargetGpuVa || !SizeBytes) return;
    pageCount = (SizeBytes + GCL_PG - 1ULL) / GCL_PG;
    if (pageCount == 0ULL || pageCount > GCL_BIG_MAX_PAGES) return;

    ExAcquireFastMutex(&Hw->SubmitLock);
    if (TargetGpuVa >= GCL_USER_VA_BASE &&
        TargetGpuVa + pageCount * GCL_PG <= GCL_USER_VA_BASE + (ULONGLONG)GCL_MAX_USER_PTS * 512ULL * GCL_PG) {
        ULONG startPage = (ULONG)((TargetGpuVa - GCL_USER_VA_BASE) / GCL_PG);
        for (i = 0; i < (ULONG)pageCount; i++) {
            ULONG slot = startPage + i;
            ULONG ptIdx = slot / 512U;
            if (ptIdx < GCL_MAX_USER_PTS && Hw->UserPts[ptIdx].Cpu) {
                ((u64 *)Hw->UserPts[ptIdx].Cpu)[slot % 512U] = 0ULL;
            }
        }
    } else if (TargetGpuVa >= GCL_BIG_VA_BASE &&
               TargetGpuVa + pageCount * GCL_PG <= GCL_BIG_VA_BASE + GCL_BIG_MAX_PAGES * GCL_PG) {
        ULONGLONG startPage = (TargetGpuVa - GCL_BIG_VA_BASE) / GCL_PG;
        for (i = 0; i < (ULONG)pageCount; ) {
            ULONGLONG slot = startPage + i;
            ULONGLONG ptAbsCur = slot / 512ULL;
            ULONG p1 = (ULONG)(ptAbsCur / 256ULL);
            ULONG p0 = (ULONG)(ptAbsCur % 256ULL);
            if (p1 < GCL_BIG_PDE1_COUNT && Hw->BigPde0[p1].Cpu) {
                if ((slot & 511ULL) == 0ULL && ((ULONG)pageCount - i) >= 512U &&
                    (!Hw->BigPts[p1] || !Hw->BigPts[p1][p0].Cpu)) {
                    ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 0U] = 0ULL;
                    i += 512U;
                    continue;
                }
                if (Hw->BigPts[p1] && Hw->BigPts[p1][p0].Cpu) {
                    ((u64 *)Hw->BigPts[p1][p0].Cpu)[(ULONG)(slot % 512ULL)] = 0ULL;
                }
            }
            i++;
        }
    }
    Hw->TlbDirty = TRUE;
    KeMemoryBarrier();
    if (!DeferTlb) {
        GclTlbInvalidate(Hw);
        Hw->TlbDirty = FALSE;
    }
    GclPublishUmState(Hw);
    ExReleaseFastMutex(&Hw->SubmitLock);
}

VOID GclHwUnmapPeerAtVa(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG TargetGpuVa,
    _In_ ULONGLONG SizeBytes)
{
    GclHwUnmapPeerAtVaEx(Hw, TargetGpuVa, SizeBytes, FALSE);
}

VOID GclHwFlushTlb(_Inout_ GCL_HW_CTX *Hw)
{
    if (!Hw || !Hw->HwReady) return;
    ExAcquireFastMutex(&Hw->SubmitLock);
    if (Hw->TlbDirty) {
        KeMemoryBarrier();
        GclTlbInvalidate(Hw);
        Hw->TlbDirty = FALSE;
        GclPublishUmState(Hw);
    }
    ExReleaseFastMutex(&Hw->SubmitLock);
}

NTSTATUS GclHwMapPeerBar1(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG PeerBar1Pa,
    _In_ ULONGLONG SizeBytes,
    _Out_ ULONGLONG *GpuVaOut,
    _Out_ ULONG *PagesOut)
{
    ULONGLONG alignedPa = PeerBar1Pa & ~(ULONGLONG)(GCL_PG - 1ULL);
    ULONGLONG off = PeerBar1Pa - alignedPa;
    ULONGLONG total = (off + SizeBytes + GCL_PG - 1ULL) & ~(ULONGLONG)(GCL_PG - 1ULL);
    ULONG pages;
    ULONGLONG va = 0ULL;
    NTSTATUS st;
    *GpuVaOut = 0ULL;
    *PagesOut = 0U;
    if (!Hw->HwReady || !PeerBar1Pa || !SizeBytes || total > (32ULL << 30)) {
        return STATUS_INVALID_PARAMETER;
    }
    pages = (ULONG)(total / GCL_PG);
    st = GclHwMapBigContig(Hw, alignedPa, pages, TRUE, &va);
    if (!NT_SUCCESS(st)) return st;
    *GpuVaOut = va + off;
    *PagesOut = pages;
    return STATUS_SUCCESS;
}

VOID GclHwUnmapPeerBar1(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount)
{
    GclHwUnmapBigSys(Hw, GpuVa & ~(ULONGLONG)(GCL_PG - 1ULL), PageCount);
}

/* Coalesce [StartPage, StartPage + PageCount) back into a span table (caller holds SubmitLock). */
static VOID GclReturnSpanCoalesced(
    _Inout_updates_(MaxSpans) GCL_VRAM_SPAN *Spans,
    _In_ ULONG MaxSpans,
    _In_ ULONGLONG StartPage,
    _In_ ULONGLONG PageCount);

static VOID GclReturnBigVaSpanLocked(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG StartPage,
    _In_ ULONGLONG PageCount)
{
    GclReturnSpanCoalesced(Hw->BigVaSpans, GCL_MAX_VA_SPANS, StartPage, PageCount);
}

/* Populate a freshly allocated 4 KiB PT from a GA102 MMU v2 2 MiB leaf PTE, preserving
 * exact PA and all flag bits (aperture/vol/cache/kind/RO/atomic/priv) for untouched entries. */
static VOID GclFillSplitPt(_Out_writes_(512) u64 *Pt, _In_ u64 LeafPte)
{
    gcl_mmu_fill_split_pt(Pt, LeafPte);
}

/* Split a 2 MiB PDE0 leaf into 512 x 4 KiB PTEs at PASSIVE_LEVEL (must NOT hold SubmitLock). */
static NTSTATUS GclSplitBigLeafPt(_Inout_ GCL_HW_CTX *Hw, _In_ ULONG p1, _In_ ULONG p0)
{
    GCL_DMA_BUF newPt;
    BOOLEAN needSplit = FALSE;
    u64 *pde0;
    u64 leafPte;

    if (!Hw || p1 >= GCL_BIG_PDE1_COUNT || p0 >= 256U) return STATUS_INVALID_PARAMETER;

    ExAcquireFastMutex(&Hw->SubmitLock);
    if (Hw->BigPde0[p1].Cpu && Hw->BigPts[p1] && !Hw->BigPts[p1][p0].Cpu) {
        pde0 = (u64 *)Hw->BigPde0[p1].Cpu;
        if ((pde0[p0 * 2U + 0U] & 1ULL) != 0ULL) {
            needSplit = TRUE;
        }
    }
    ExReleaseFastMutex(&Hw->SubmitLock);

    if (!needSplit) return STATUS_SUCCESS;

    if (!GclAllocDma(Hw, GCL_PG, &newPt)) {
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    ExAcquireFastMutex(&Hw->SubmitLock);
    if (Hw->BigPde0[p1].Cpu && Hw->BigPts[p1] && !Hw->BigPts[p1][p0].Cpu) {
        pde0 = (u64 *)Hw->BigPde0[p1].Cpu;
        leafPte = pde0[p0 * 2U + 0U];
        if ((leafPte & 1ULL) != 0ULL) {
            GclFillSplitPt((u64 *)newPt.Cpu, leafPte);
            KeMemoryBarrier();
            Hw->BigPts[p1][p0] = newPt;
            pde0[p0 * 2U + 1U] = GclMakePdeSys(newPt.Pa);
            KeMemoryBarrier();
            pde0[p0 * 2U + 0U] = 0ULL;
            newPt.Handle = NULL;
        }
    }
    ExReleaseFastMutex(&Hw->SubmitLock);

    if (newPt.Handle) {
        GclFreeDma(&newPt);
    }
    return STATUS_SUCCESS;
}

NTSTATUS GclHwMapBigSys(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_(MdlCount) PMDL *Mdls,
    _In_ ULONG MdlCount,
    _In_ ULONG TotalPages,
    _In_ BOOLEAN Cached,
    _Out_ ULONGLONG *GpuVaOut)
{
    ULONGLONG startPage = 0, bestStart = ~0ULL;
    ULONG i, m, bestIdx = GCL_MAX_VA_SPANS;
    u64 *pde1 = (u64 *)(Hw->ImageBuf.Cpu + 2U * GCL_PG);
    NTSTATUS wst;
    NTSTATUS failSt = STATUS_INSUFFICIENT_RESOURCES;

    if (!Hw->HwReady || !TotalPages || !MdlCount || !Mdls || !GpuVaOut) {
        return STATUS_INVALID_PARAMETER;
    }

    wst = GclHwWaitPending(Hw);
    if (!NT_SUCCESS(wst)) {
        return wst;
    }
    ExAcquireFastMutex(&Hw->SubmitLock);
    for (i = 0; i < GCL_MAX_VA_SPANS; i++) {
        if (Hw->BigVaSpans[i].Used && Hw->BigVaSpans[i].CountPages >= TotalPages &&
            Hw->BigVaSpans[i].StartPage < bestStart) {
            bestStart = Hw->BigVaSpans[i].StartPage;
            bestIdx = i;
        }
    }
    if (bestIdx >= GCL_MAX_VA_SPANS) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return STATUS_INSUFFICIENT_RESOURCES;
    }
    startPage = Hw->BigVaSpans[bestIdx].StartPage;
    Hw->BigVaSpans[bestIdx].StartPage += TotalPages;
    Hw->BigVaSpans[bestIdx].CountPages -= TotalPages;
    if (Hw->BigVaSpans[bestIdx].CountPages == 0) Hw->BigVaSpans[bestIdx].Used = FALSE;
    ExReleaseFastMutex(&Hw->SubmitLock);

    {
        ULONGLONG endPage;
        ULONGLONG firstPtAbs;
        ULONGLONG lastPtAbs;
        ULONGLONG ptAbs;
        if (startPage >= GCL_BIG_MAX_PAGES || TotalPages > GCL_BIG_MAX_PAGES - startPage) {
            failSt = STATUS_INSUFFICIENT_RESOURCES;
            goto fail_span;
        }
        endPage = startPage + TotalPages;
        firstPtAbs = startPage / 512ULL;
        lastPtAbs = (endPage - 1ULL) / 512ULL;
        for (ptAbs = firstPtAbs; ptAbs <= lastPtAbs; ptAbs++) {
            ULONG p1 = (ULONG)(ptAbs / 256ULL);
            ULONG p0 = (ULONG)(ptAbs % 256ULL);
            if (p1 >= GCL_BIG_PDE1_COUNT) {
                failSt = STATUS_INSUFFICIENT_RESOURCES;
                goto fail_span;
            }
            if (!Hw->BigPde0[p1].Cpu) {
                GCL_DMA_BUF newPde0;
                GCL_DMA_BUF *ptArr = (GCL_DMA_BUF *)ExAllocatePool2(
                    POOL_FLAG_NON_PAGED, 256ULL * sizeof(GCL_DMA_BUF), 'tPgB');
                if (!ptArr) {
                    failSt = STATUS_INSUFFICIENT_RESOURCES;
                    goto fail_span;
                }
                if (!GclAllocDma(Hw, GCL_PG, &newPde0)) {
                    ExFreePoolWithTag(ptArr, 'tPgB');
                    failSt = STATUS_INSUFFICIENT_RESOURCES;
                    goto fail_span;
                }
                ExAcquireFastMutex(&Hw->SubmitLock);
                if (!Hw->BigPde0[p1].Cpu) {
                    Hw->BigPde0[p1] = newPde0;
                    Hw->BigPts[p1] = ptArr;
                    pde1[GCL_BIG_PDE1_START + p1] = GclMakePdeSys(newPde0.Pa);
                    newPde0.Handle = NULL;
                    ptArr = NULL;
                }
                ExReleaseFastMutex(&Hw->SubmitLock);
                if (newPde0.Handle) GclFreeDma(&newPde0);
                if (ptArr) ExFreePoolWithTag(ptArr, 'tPgB');
            }
            if (!Hw->BigPts[p1]) {
                failSt = STATUS_INSUFFICIENT_RESOURCES;
                goto fail_span;
            }
            if (!Hw->BigPts[p1][p0].Cpu) {
                NTSTATUS sst = GclSplitBigLeafPt(Hw, p1, p0);
                if (!NT_SUCCESS(sst)) {
                    failSt = sst;
                    goto fail_span;
                }
                if (!Hw->BigPts[p1][p0].Cpu) {
                    GCL_DMA_BUF newPt;
                    if (!GclAllocDma(Hw, GCL_PG, &newPt)) {
                        failSt = STATUS_INSUFFICIENT_RESOURCES;
                        goto fail_span;
                    }
                    ExAcquireFastMutex(&Hw->SubmitLock);
                    if (!Hw->BigPts[p1][p0].Cpu) {
                        u64 *pde0 = (u64 *)Hw->BigPde0[p1].Cpu;
                        u64 leafPte = pde0[p0 * 2U + 0U];
                        if ((leafPte & 1ULL) != 0ULL) {
                            GclFillSplitPt((u64 *)newPt.Cpu, leafPte);
                            KeMemoryBarrier();
                        }
                        Hw->BigPts[p1][p0] = newPt;
                        pde0[p0 * 2U + 0U] = 0ULL;
                        pde0[p0 * 2U + 1U] = GclMakePdeSys(newPt.Pa);
                        newPt.Handle = NULL;
                    }
                    ExReleaseFastMutex(&Hw->SubmitLock);
                    if (newPt.Handle) GclFreeDma(&newPt);
                }
            }
        }
    }

    ExAcquireFastMutex(&Hw->SubmitLock);
    {
        ULONGLONG slot = startPage;
        for (m = 0; m < MdlCount; m++) {
            PMDL mdl = Mdls[m];
            ULONG nPfn = ADDRESS_AND_SIZE_TO_SPAN_PAGES(MmGetMdlVirtualAddress(mdl), MmGetMdlByteCount(mdl));
            PPFN_NUMBER pfns = MmGetMdlPfnArray(mdl);
            for (i = 0; i < nPfn && (slot - startPage) < TotalPages; i++, slot++) {
                ULONGLONG ptAbs = slot / 512ULL;
                ULONG p1 = (ULONG)(ptAbs / 256ULL);
                ULONG p0 = (ULONG)(ptAbs % 256ULL);
                ((u64 *)Hw->BigPts[p1][p0].Cpu)[(ULONG)(slot % 512ULL)] =
                    Cached ? GclMakePteSysCached((u64)pfns[i] << 12)
                           : GclMakePteSys((u64)pfns[i] << 12);
            }
        }
    }
    Hw->DataDirty = TRUE;
    KeMemoryBarrier();
    GclTlbInvalidate(Hw);
    Hw->TlbDirty = FALSE;
    GclPublishUmState(Hw);
    ExReleaseFastMutex(&Hw->SubmitLock);

    *GpuVaOut = GCL_BIG_VA_BASE + startPage * GCL_PG;
    return STATUS_SUCCESS;

fail_span:
    ExAcquireFastMutex(&Hw->SubmitLock);
    GclReturnBigVaSpanLocked(Hw, startPage, TotalPages);
    ExReleaseFastMutex(&Hw->SubmitLock);
    return failSt;
}

/* Coalesce [StartPage, StartPage + PageCount) back into a span table (caller holds SubmitLock). */
static VOID GclReturnSpanCoalesced(
    _Inout_updates_(MaxSpans) GCL_VRAM_SPAN *Spans,
    _In_ ULONG MaxSpans,
    _In_ ULONGLONG StartPage,
    _In_ ULONGLONG PageCount)
{
    gcl_rs_span_return_coalesced(Spans, MaxSpans, StartPage, PageCount);
}

static NTSTATUS GclHwUnmapBigVramEx(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount,
    _In_ BOOLEAN Force)
{
    ULONGLONG startPage, endPage, firstPtAbs, lastPtAbs, ptAbs;
    ULONG i;
    NTSTATUS wst;

    if (!PageCount || GpuVa < GCL_BIG_VA_BASE) return STATUS_SUCCESS;
    startPage = (GpuVa - GCL_BIG_VA_BASE) / GCL_PG;
    if (startPage >= GCL_BIG_MAX_PAGES || PageCount > GCL_BIG_MAX_PAGES - startPage) return STATUS_INVALID_PARAMETER;
    endPage = startPage + PageCount;

    wst = GclHwWaitPending(Hw);
    if (!NT_SUCCESS(wst) && !Force) return wst;

    /* Split any partially covered 2 MiB PDE0 leaves at PASSIVE_LEVEL before acquiring SubmitLock. */
    firstPtAbs = startPage / 512ULL;
    lastPtAbs = (endPage - 1ULL) / 512ULL;
    for (ptAbs = firstPtAbs; ptAbs <= lastPtAbs; ptAbs++) {
        ULONGLONG ptStart = ptAbs * 512ULL;
        ULONGLONG ptEnd = ptStart + 512ULL;
        if (ptStart < startPage || ptEnd > endPage) {
            ULONG p1 = (ULONG)(ptAbs / 256ULL);
            ULONG p0 = (ULONG)(ptAbs % 256ULL);
            if (p1 < GCL_BIG_PDE1_COUNT) {
                NTSTATUS sst = GclSplitBigLeafPt(Hw, p1, p0);
                if (!NT_SUCCESS(sst) && !Force) return sst;
            }
        }
    }

    ExAcquireFastMutex(&Hw->SubmitLock);
    for (i = 0; i < PageCount; ) {
        ULONGLONG slot = startPage + i;
        ULONGLONG pta = slot / 512ULL;
        ULONG p1 = (ULONG)(pta / 256ULL);
        ULONG p0 = (ULONG)(pta % 256ULL);
        if (p1 < GCL_BIG_PDE1_COUNT && Hw->BigPde0[p1].Cpu &&
            (slot & 511ULL) == 0ULL && (PageCount - i) >= 512U &&
            ((((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 0U] & 1ULL) != 0ULL)) {
            ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 0U] = 0ULL;
            ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 1U] = 0ULL;
            i += 512U;
        } else {
            if (p1 < GCL_BIG_PDE1_COUNT && Hw->BigPts[p1] && Hw->BigPts[p1][p0].Cpu) {
                ((u64 *)Hw->BigPts[p1][p0].Cpu)[(ULONG)(slot % 512ULL)] = 0ULL;
            }
            i++;
        }
    }
    Hw->DataDirty = TRUE;
    KeMemoryBarrier();
    GclTlbInvalidate(Hw);
    Hw->TlbDirty = FALSE;
    GclPublishUmState(Hw);

    GclReturnBigVaSpanLocked(Hw, startPage, PageCount);
    ExReleaseFastMutex(&Hw->SubmitLock);
    return STATUS_SUCCESS;
}

static NTSTATUS GclHwUnmapBigVram(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount)
{
    return GclHwUnmapBigVramEx(Hw, GpuVa, PageCount, FALSE);
}

NTSTATUS GclHwUnmapBigSys(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount)
{
    return GclHwUnmapBigVramEx(Hw, GpuVa, PageCount, FALSE);
}

NTSTATUS GclHwForceUnmapBigSys(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount)
{
    return GclHwUnmapBigVramEx(Hw, GpuVa, PageCount, TRUE);
}

NTSTATUS GclHwAllocVramEx(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SizeBytes,
    _In_ BOOLEAN PreferBar1,
    _Out_ ULONGLONG *GpuVaOut,
    _Out_ ULONGLONG *PhysBaseOut,
    _Out_ ULONG *PageCountOut)
{
    ULONGLONG needPages = (SizeBytes + GCL_PG - 1ULL) / GCL_PG;
    ULONGLONG startPage = 0;
    NTSTATUS st;

    if (!Hw->HwReady || !Hw->VramReady || !Hw->StagingVa || needPages == 0 || needPages > GCL_BIG_MAX_PAGES) {
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    ExAcquireFastMutex(&Hw->SubmitLock);
    if (!gcl_rs_vram_alloc_plan(
            Hw->VramSpans, GCL_MAX_VRAM_SPANS, needPages,
            Hw->Bar1MappedBasePa, Hw->Bar1MappedBytes,
            PreferBar1 ? 1U : 0U,
            Hw->Bar1WindowActive ? 1U : 0U,
            0U,
            Hw->MultiGpu ? 1U : 0U,
            &startPage)) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return STATUS_INSUFFICIENT_RESOURCES;
    }
    ExReleaseFastMutex(&Hw->SubmitLock);

    /* Route >= 2 MiB allocations into multi-PDE1 VASpace to get 2 MiB PDE0 huge pages! */
    if (needPages >= 512ULL) {
        st = GclHwMapBigVram(Hw, startPage * GCL_PG, (ULONG)needPages, GpuVaOut);
    } else {
        st = GclHwMapPagesInternal(Hw, NULL, startPage * GCL_PG, (ULONG)needPages, GpuVaOut);
        if (!NT_SUCCESS(st)) {
            st = GclHwMapBigVram(Hw, startPage * GCL_PG, (ULONG)needPages, GpuVaOut);
        }
    }
    if (!NT_SUCCESS(st)) {
        ExAcquireFastMutex(&Hw->SubmitLock);
        GclReturnSpanCoalesced(Hw->VramSpans, GCL_MAX_VRAM_SPANS, startPage, needPages);
        ExReleaseFastMutex(&Hw->SubmitLock);
        return st;
    }
    *PhysBaseOut = startPage * GCL_PG;
    *PageCountOut = (ULONG)needPages;
    return STATUS_SUCCESS;
}

NTSTATUS GclHwAllocVram(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SizeBytes,
    _Out_ ULONGLONG *GpuVaOut,
    _Out_ ULONGLONG *PhysBaseOut,
    _Out_ ULONG *PageCountOut)
{
    return GclHwAllocVramEx(Hw, SizeBytes, FALSE, GpuVaOut, PhysBaseOut, PageCountOut);
}

static NTSTATUS GclHwAllocVramTop(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SizeBytes,
    _Out_ ULONGLONG *GpuVaOut,
    _Out_ ULONGLONG *PhysBaseOut,
    _Out_ ULONG *PageCountOut)
{
    ULONGLONG needPages = (SizeBytes + GCL_PG - 1ULL) / GCL_PG;
    ULONGLONG startPage = 0;
    NTSTATUS st;

    if (!Hw->HwReady || !Hw->VramReady || !Hw->StagingVa || needPages == 0 || needPages > GCL_BIG_MAX_PAGES) {
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    ExAcquireFastMutex(&Hw->SubmitLock);
    if (!gcl_rs_span_alloc_top(Hw->VramSpans, GCL_MAX_VRAM_SPANS, needPages, &startPage)) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return GclHwAllocVramEx(Hw, SizeBytes, TRUE, GpuVaOut, PhysBaseOut, PageCountOut);
    }
    ExReleaseFastMutex(&Hw->SubmitLock);

    st = GclHwMapBigVram(Hw, startPage * GCL_PG, (ULONG)needPages, GpuVaOut);
    if (!NT_SUCCESS(st)) {
        ExAcquireFastMutex(&Hw->SubmitLock);
        GclReturnSpanCoalesced(Hw->VramSpans, GCL_MAX_VRAM_SPANS, startPage, needPages);
        ExReleaseFastMutex(&Hw->SubmitLock);
        return st;
    }
    *PhysBaseOut = startPage * GCL_PG;
    *PageCountOut = (ULONG)needPages;
    return STATUS_SUCCESS;
}

VOID GclHwFreeVram(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONGLONG PhysBase,
    _In_ ULONG PageCount)
{
    ULONGLONG startPage = PhysBase / GCL_PG;
    NTSTATUS ust = STATUS_SUCCESS;

    if (GpuVa >= GCL_BIG_VA_BASE) {
        ust = GclHwUnmapBigVram(Hw, GpuVa, PageCount);
    } else {
        ust = GclHwUnmapPages(Hw, GpuVa, PageCount);
    }
    if (!NT_SUCCESS(ust)) return;

    ExAcquireFastMutex(&Hw->SubmitLock);
    GclReturnSpanCoalesced(Hw->VramSpans, GCL_MAX_VRAM_SPANS, startPage, PageCount);
    ExReleaseFastMutex(&Hw->SubmitLock);
}

NTSTATUS GclHwVmmReserveVa(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SizeBytes,
    _Out_ ULONGLONG *GpuVaOut,
    _Out_ ULONG *PagesOut)
{
    ULONGLONG needPages = (SizeBytes + GCL_PG - 1ULL) / GCL_PG;
    ULONGLONG bestCand = ~0ULL;

    if (!Hw->HwReady || needPages == 0ULL || needPages > GCL_BIG_MAX_PAGES) {
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    ExAcquireFastMutex(&Hw->SubmitLock);
    if (!gcl_rs_span_alloc(Hw->BigVaSpans, GCL_MAX_VA_SPANS, needPages, 512ULL, 0U, &bestCand)) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return STATUS_INSUFFICIENT_RESOURCES;
    }
    ExReleaseFastMutex(&Hw->SubmitLock);

    *GpuVaOut = GCL_BIG_VA_BASE + bestCand * GCL_PG;
    *PagesOut = (ULONG)needPages;
    return STATUS_SUCCESS;
}

VOID GclHwVmmUnmap(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount)
{
    ULONGLONG startPage, endPage, firstPtAbs, lastPtAbs, ptAbs;
    ULONG i;
    NTSTATUS wst;

    if (!PageCount || GpuVa < GCL_BIG_VA_BASE) return;
    startPage = (GpuVa - GCL_BIG_VA_BASE) / GCL_PG;
    if (startPage >= GCL_BIG_MAX_PAGES || PageCount > GCL_BIG_MAX_PAGES - startPage) return;
    endPage = startPage + PageCount;

    wst = GclHwWaitPending(Hw);
    if (!NT_SUCCESS(wst)) return;

    /* Split any partially covered 2 MiB PDE0 leaves at PASSIVE_LEVEL before acquiring SubmitLock. */
    firstPtAbs = startPage / 512ULL;
    lastPtAbs = (endPage - 1ULL) / 512ULL;
    for (ptAbs = firstPtAbs; ptAbs <= lastPtAbs; ptAbs++) {
        ULONGLONG ptStart = ptAbs * 512ULL;
        ULONGLONG ptEnd = ptStart + 512ULL;
        if (ptStart < startPage || ptEnd > endPage) {
            ULONG p1 = (ULONG)(ptAbs / 256ULL);
            ULONG p0 = (ULONG)(ptAbs % 256ULL);
            if (p1 < GCL_BIG_PDE1_COUNT) {
                if (!NT_SUCCESS(GclSplitBigLeafPt(Hw, p1, p0))) return;
            }
        }
    }

    ExAcquireFastMutex(&Hw->SubmitLock);
    for (i = 0; i < PageCount; ) {
        ULONGLONG slot = startPage + i;
        ULONGLONG pta = slot / 512ULL;
        ULONG p1 = (ULONG)(pta / 256ULL);
        ULONG p0 = (ULONG)(pta % 256ULL);
        if (p1 < GCL_BIG_PDE1_COUNT && Hw->BigPde0[p1].Cpu &&
            (slot & 511ULL) == 0ULL && (PageCount - i) >= 512U &&
            ((((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 0U] & 1ULL) != 0ULL)) {
            ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 0U] = 0ULL;
            ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 1U] = 0ULL;
            i += 512U;
        } else {
            if (p1 < GCL_BIG_PDE1_COUNT && Hw->BigPts[p1] && Hw->BigPts[p1][p0].Cpu) {
                ((u64 *)Hw->BigPts[p1][p0].Cpu)[(ULONG)(slot % 512ULL)] = 0ULL;
            }
            i++;
        }
    }
    Hw->LastWindow = 0xFFFFFFFFU;
    Hw->DataDirty = TRUE;
    Hw->TlbDirty = TRUE;
    GclPublishUmState(Hw);
    KeMemoryBarrier();
    GclTlbInvalidate(Hw);
    Hw->TlbDirty = FALSE;
    GclPublishUmState(Hw);
    ExReleaseFastMutex(&Hw->SubmitLock);
}

VOID GclHwVmmFreeVa(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount)
{
    ULONGLONG startPage;
    if (!PageCount || GpuVa < GCL_BIG_VA_BASE) return;
    GclHwVmmUnmap(Hw, GpuVa, PageCount);
    startPage = (GpuVa - GCL_BIG_VA_BASE) / GCL_PG;
    ExAcquireFastMutex(&Hw->SubmitLock);
    GclReturnSpanCoalesced(Hw->BigVaSpans, GCL_MAX_VA_SPANS, startPage, PageCount);
    ExReleaseFastMutex(&Hw->SubmitLock);
}

NTSTATUS GclHwVmmAllocPhys(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SizeBytes,
    _Out_ ULONGLONG *PhysBaseOut,
    _Out_ ULONG *PagesOut)
{
    ULONGLONG needPages = (SizeBytes + GCL_PG - 1ULL) / GCL_PG;
    ULONGLONG startPage = 0;

    if (!Hw->HwReady || !Hw->VramReady || needPages == 0ULL || needPages > GCL_BIG_MAX_PAGES) {
        return STATUS_INSUFFICIENT_RESOURCES;
    }
    ExAcquireFastMutex(&Hw->SubmitLock);
    if (!gcl_rs_vram_alloc_plan(
            Hw->VramSpans, GCL_MAX_VRAM_SPANS, needPages,
            Hw->Bar1MappedBasePa, Hw->Bar1MappedBytes,
            0U,
            Hw->Bar1WindowActive ? 1U : 0U,
            1U,
            Hw->MultiGpu ? 1U : 0U,
            &startPage)) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return STATUS_INSUFFICIENT_RESOURCES;
    }
    ExReleaseFastMutex(&Hw->SubmitLock);

    *PhysBaseOut = startPage * GCL_PG;
    *PagesOut = (ULONG)needPages;
    return STATUS_SUCCESS;
}

VOID GclHwVmmFreePhys(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG PhysBase,
    _In_ ULONG PageCount)
{
    if (!PageCount) return;
    ExAcquireFastMutex(&Hw->SubmitLock);
    GclReturnSpanCoalesced(Hw->VramSpans, GCL_MAX_VRAM_SPANS, PhysBase / GCL_PG, PageCount);
    ExReleaseFastMutex(&Hw->SubmitLock);
}

NTSTATUS GclHwVmmMap(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONGLONG PhysBase,
    _In_ ULONG PageCount)
{
    ULONGLONG startPage, endPage, firstPtAbs, lastPtAbs, ptAbs;
    ULONG i;
    u64 *pde1 = (u64 *)(Hw->ImageBuf.Cpu + 2U * GCL_PG);

    if (!Hw->HwReady || !Hw->VramReady || !PageCount || GpuVa < GCL_BIG_VA_BASE) {
        return STATUS_INVALID_PARAMETER;
    }
    startPage = (GpuVa - GCL_BIG_VA_BASE) / GCL_PG;
    if (startPage >= GCL_BIG_MAX_PAGES || PageCount > GCL_BIG_MAX_PAGES - startPage) {
        return STATUS_INVALID_PARAMETER;
    }
    endPage = startPage + PageCount;

    {
        NTSTATUS wst = GclHwWaitPending(Hw);
        if (!NT_SUCCESS(wst)) return wst;
    }

    firstPtAbs = startPage / 512ULL;
    lastPtAbs = (endPage - 1ULL) / 512ULL;
    {
        GCL_DMA_BUF *freePts = NULL;
        ULONG nFreePts = 0U, fi;
        NTSTATUS prepStatus = STATUS_SUCCESS;
        for (ptAbs = firstPtAbs; ptAbs <= lastPtAbs; ptAbs++) {
        ULONG p1 = (ULONG)(ptAbs / 256ULL);
        ULONG p0 = (ULONG)(ptAbs % 256ULL);
        ULONGLONG ptStart = ptAbs * 512ULL;
        ULONGLONG ptEnd = ptStart + 512ULL;
        BOOLEAN full2M = (ptStart >= startPage && ptEnd <= endPage &&
                          (((PhysBase + (ptStart - startPage) * GCL_PG) & 0x1FFFFFULL) == 0ULL));
        if (p1 >= GCL_BIG_PDE1_COUNT) { prepStatus = STATUS_INSUFFICIENT_RESOURCES; break; }
        if (!Hw->BigPde0[p1].Cpu) {
            GCL_DMA_BUF newPde0;
            GCL_DMA_BUF *ptArr = (GCL_DMA_BUF *)ExAllocatePool2(
                POOL_FLAG_NON_PAGED, 256ULL * sizeof(GCL_DMA_BUF), 'tPgB');
            if (!ptArr) { prepStatus = STATUS_INSUFFICIENT_RESOURCES; break; }
            if (!GclAllocDma(Hw, GCL_PG, &newPde0)) {
                ExFreePoolWithTag(ptArr, 'tPgB');
                prepStatus = STATUS_INSUFFICIENT_RESOURCES;
                break;
            }
            ExAcquireFastMutex(&Hw->SubmitLock);
            if (!Hw->BigPde0[p1].Cpu) {
                Hw->BigPde0[p1] = newPde0;
                Hw->BigPts[p1] = ptArr;
                pde1[GCL_BIG_PDE1_START + p1] = GclMakePdeSys(newPde0.Pa);
                newPde0.Handle = NULL;
                ptArr = NULL;
            }
            ExReleaseFastMutex(&Hw->SubmitLock);
            if (newPde0.Handle) GclFreeDma(&newPde0);
            if (ptArr) ExFreePoolWithTag(ptArr, 'tPgB');
        }
        if (full2M && Hw->BigPts[p1] && Hw->BigPts[p1][p0].Cpu) {
            if (!freePts) {
                freePts = (GCL_DMA_BUF *)ExAllocatePool2(
                    POOL_FLAG_NON_PAGED, 32U * sizeof(GCL_DMA_BUF), 'fPtG');
                if (!freePts) { prepStatus = STATUS_INSUFFICIENT_RESOURCES; break; }
            }
            if (nFreePts == 32U) {
                GclHwWaitPending(Hw);
                ExAcquireFastMutex(&Hw->SubmitLock);
                KeMemoryBarrier();
                GclTlbInvalidate(Hw);
                ExReleaseFastMutex(&Hw->SubmitLock);
                for (fi = 0U; fi < nFreePts; fi++) GclFreeDma(&freePts[fi]);
                nFreePts = 0U;
            }
            ExAcquireFastMutex(&Hw->SubmitLock);
            if (Hw->BigPts[p1] && Hw->BigPts[p1][p0].Cpu) {
                ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 1U] = 0ULL;
                freePts[nFreePts++] = Hw->BigPts[p1][p0];
                RtlZeroMemory(&Hw->BigPts[p1][p0], sizeof(GCL_DMA_BUF));
                Hw->TlbDirty = TRUE;
            }
            ExReleaseFastMutex(&Hw->SubmitLock);
        } else if (!full2M && Hw->BigPts[p1] && !Hw->BigPts[p1][p0].Cpu) {
            NTSTATUS sst = GclSplitBigLeafPt(Hw, p1, p0);
            if (!NT_SUCCESS(sst)) { prepStatus = sst; break; }
            if (!Hw->BigPts[p1][p0].Cpu) {
                GCL_DMA_BUF newPt;
                if (!GclAllocDma(Hw, GCL_PG, &newPt)) { prepStatus = STATUS_INSUFFICIENT_RESOURCES; break; }
                ExAcquireFastMutex(&Hw->SubmitLock);
                if (!Hw->BigPts[p1][p0].Cpu) {
                    u64 *pde0 = (u64 *)Hw->BigPde0[p1].Cpu;
                    u64 leafPte = pde0[p0 * 2U + 0U];
                    if ((leafPte & 1ULL) != 0ULL) {
                        /* Preserve existing 2 MiB leaf entries if installed concurrently. */
                        GclFillSplitPt((u64 *)newPt.Cpu, leafPte);
                        KeMemoryBarrier();
                    }
                    Hw->BigPts[p1][p0] = newPt;
                    pde0[p0 * 2U + 1U] = GclMakePdeSys(newPt.Pa);
                    KeMemoryBarrier();
                    pde0[p0 * 2U + 0U] = 0ULL;
                    newPt.Handle = NULL;
                }
                ExReleaseFastMutex(&Hw->SubmitLock);
                if (newPt.Handle) GclFreeDma(&newPt);
            }
        }
        }
        if (nFreePts > 0U) {
            GclHwWaitPending(Hw);
            ExAcquireFastMutex(&Hw->SubmitLock);
            KeMemoryBarrier();
            GclTlbInvalidate(Hw);
            ExReleaseFastMutex(&Hw->SubmitLock);
            for (fi = 0U; fi < nFreePts; fi++) GclFreeDma(&freePts[fi]);
        }
        if (freePts) ExFreePoolWithTag(freePts, 'fPtG');
        if (!NT_SUCCESS(prepStatus)) return prepStatus;
    }

    ExAcquireFastMutex(&Hw->SubmitLock);
    for (i = 0; i < PageCount; ) {
        ULONGLONG slot = startPage + i;
        ULONGLONG pta = slot / 512ULL;
        ULONG p1 = (ULONG)(pta / 256ULL);
        ULONG p0 = (ULONG)(pta % 256ULL);
        ULONGLONG pa = PhysBase + (ULONGLONG)i * GCL_PG;
        if ((slot & 511ULL) == 0ULL && (PageCount - i) >= 512U &&
            (pa & 0x1FFFFFULL) == 0ULL && !Hw->BigPts[p1][p0].Cpu) {
            ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 0U] = GclMakePteVid(pa);
            ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 1U] = 0ULL;
            i += 512U;
        } else {
            if (Hw->BigPts[p1] && Hw->BigPts[p1][p0].Cpu) {
                ((u64 *)Hw->BigPts[p1][p0].Cpu)[(ULONG)(slot % 512ULL)] = GclMakePteVid(pa);
            }
            i++;
        }
    }
    Hw->LastWindow = 0xFFFFFFFFU;
    Hw->DataDirty = TRUE;
    Hw->TlbDirty = TRUE;
    GclPublishUmState(Hw);
    KeMemoryBarrier();
    GclTlbInvalidate(Hw);
    Hw->TlbDirty = FALSE;
    GclPublishUmState(Hw);
    ExReleaseFastMutex(&Hw->SubmitLock);
    return STATUS_SUCCESS;
}

/* Hardware Copy Engine (NVC7B5 / GRCE subchannel 4) direct 1-byte granular DMA.
 * Zero SM occupancy, full PCIe Gen4 line rate, automatic fallback if CE unavailable. */
static NTSTATUS GclWaitCe2TagLocked(_Inout_ GCL_HW_CTX *Hw, _In_ u32 WaitTag)
{
    volatile u32 *ce2Sem;
    u64 qpcFreq = Hw->QpcFreq ? (u64)Hw->QpcFreq : 10000000ULL;
    u64 deadline = 0ULL;
    u32 spins = 0U;
    if (!WaitTag || !Hw->KernelSemBuf.Cpu) return STATUS_SUCCESS;
    ce2Sem = (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380);
    while ((INT32)(*ce2Sem - WaitTag) < 0) {
        if ((++spins & 511U) == 0U) {
            u64 now = (u64)KeQueryPerformanceCounter(NULL).QuadPart;
            if (!deadline) deadline = now + (qpcFreq * 3ULL);
            else if (now >= deadline) {
                Hw->PendingRc = -110;
                return STATUS_IO_TIMEOUT;
            }
            KeStallExecutionProcessor(1U);
        } else {
            YieldProcessor();
        }
    }
    return STATUS_SUCCESS;
}

static NTSTATUS GclHwCeCopyEx(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SrcVa,
    _In_ ULONGLONG DstVa,
    _In_ ULONGLONG Bytes,
    _In_ BOOLEAN Async,
    _In_ BOOLEAN WaitGr,
    _Out_opt_ ULONG *OutTag)
{
    BOOLEAN useCe2 = (Hw->Ce2Ready && !Hw->Ce2Disabled && Hw->Ce2RingBuf.Cpu != NULL && Hw->Ce2UserdPa != 0ULL);
    volatile u32 *sem = useCe2 ? (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380) : (volatile u32 *)Hw->KernelSemBuf.Cpu;
    u64 *ring = useCe2 ? (u64 *)Hw->Ce2RingBuf.Cpu : (u64 *)(Hw->ImageBuf.Cpu + 5U * GCL_PG);
    ULONG ceSlot = 0U;
    u32 *push = (u32 *)(Hw->KernelPushBuf.Cpu + 2U * GCL_PG);
    u64 vaPush = GCL_CTRL_VA_BASE + 210ULL * GCL_PG;
    u64 vaSem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG + (useCe2 ? 0x380ULL : 0ULL);
    u64 paUserd = useCe2 ? Hw->Ce2UserdPa : Hw->ApAddr[1];
    u32 selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
    u32 offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
    u32 rl = useCe2 ? Hw->Ce2Runlist : Hw->Runlist;
    u64 done = 0ULL;
    NTSTATUS st = STATUS_SUCCESS;

    if (!Hw->HwReady || (!useCe2 && (!Hw->CeReady || Hw->CeDisabled)) || !SrcVa || !DstVa || !Bytes) {
        return STATUS_NOT_SUPPORTED;
    }
    if (OutTag) *OutTag = 0U;
    ExAcquireFastMutex(&Hw->SubmitLock);
    GclSyncFromUmState(Hw);
    if (!Async) {
        if (WaitGr) {
            if (Hw->PendingTag || Hw->Ce2PendingTag) {
                st = GclWaitPendingLocked(Hw);
                if (!NT_SUCCESS(st)) {
                    ExReleaseFastMutex(&Hw->SubmitLock);
                    return st;
                }
            }
        } else if (useCe2 && Hw->Ce2PendingTag) {
            st = GclWaitCe2TagLocked(Hw, Hw->Ce2PendingTag);
            if (!NT_SUCCESS(st)) {
                ExReleaseFastMutex(&Hw->SubmitLock);
                return st;
            }
        }
    }

    if (Async && Bytes > (64ULL * 1024ULL * 1024ULL)) Async = FALSE;
    while (done < Bytes) {
        ULONG nw = 0U;
        u32 tag;
        u32 nextPut;
        if (Async) {
            if (useCe2) {
                ceSlot = Hw->Ce2RingIdx & 255U;
                Hw->Ce2RingIdx = (ceSlot + 1U) & 255U;
                if (Hw->Ce2RingTag[ceSlot]) {
                    st = GclWaitCe2TagLocked(Hw, Hw->Ce2RingTag[ceSlot]);
                    if (!NT_SUCCESS(st)) { ExReleaseFastMutex(&Hw->SubmitLock); return st; }
                }
            } else {
                ceSlot = Hw->CeRingIdx & 255U;
                Hw->CeRingIdx = (ceSlot + 1U) & 255U;
                if (Hw->CeRingTag[ceSlot]) {
                    st = GclWaitTagLocked(Hw, Hw->CeRingTag[ceSlot]);
                    if (!NT_SUCCESS(st)) { ExReleaseFastMutex(&Hw->SubmitLock); return st; }
                }
            }
            push = (u32 *)(Hw->KernelPushBuf.Cpu + 2U * GCL_PG + (SIZE_T)ceSlot * 256U);
            vaPush = GCL_CTRL_VA_BASE + 210ULL * GCL_PG + (u64)ceSlot * 256ULL;
        } else {
            push = (u32 *)(Hw->KernelPushBuf.Cpu + 18U * GCL_PG);
            vaPush = GCL_CTRL_VA_BASE + 226ULL * GCL_PG;
        }
        if (useCe2) {
            tag = ++Hw->Ce2NextTag;
            nextPut = Hw->Ce2Put;
            if (!tag) {
                if (Hw->Ce2PendingTag) {
                    st = GclWaitCe2TagLocked(Hw, Hw->Ce2PendingTag);
                    if (!NT_SUCCESS(st)) {
                        Hw->Ce2Disabled = TRUE;
                        Hw->Ce2Ready = FALSE;
                        GclPublishUmState(Hw);
                        ExReleaseFastMutex(&Hw->SubmitLock);
                        return st;
                    }
                    Hw->Ce2PendingTag = 0U;
                }
                Hw->Ce2SyncedOnGrTag = 0U;
                tag = ++Hw->Ce2NextTag;
                *sem = 0U;
                if (Hw->KernelSemBuf.Cpu) {
                    volatile u32 *umState = (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x100);
                    umState[17] = 0U;
                    umState[18] = 0U;
                    KeMemoryBarrier();
                }
            }
        } else {
            tag = ++Hw->NextTag;
            nextPut = Hw->Put;
            if (!tag) { tag = ++Hw->NextTag; *sem = 0U; }
        }

        {
            ULONG acqWords = 0U;
            if (done == 0ULL && Async && useCe2 && WaitGr && Hw->PendingTag != 0U && Hw->KernelSemBuf.Cpu) {
                volatile u32 *grSem = (volatile u32 *)Hw->KernelSemBuf.Cpu;
                if ((INT32)(*grSem - Hw->PendingTag) < 0) {
                    acqWords = gcl_rs_pb_emit_sem_execute(
                        push, 6U, GCL_CTRL_VA_BASE + 12ULL * GCL_PG, Hw->PendingTag, 0x00001003U);
                }
            }
            ULONG capWords = (Async ? 64U : 1024U) - acqWords;
            ULONG maxWords = (Async ? 64U : 1020U) - acqWords;
            u64 nextDone = done;
            nw = acqWords + (ULONG)gcl_hw_emit_ce_linear(
                push + acqWords, capWords, Hw->CopyClass, SrcVa, DstVa, Bytes, done,
                maxWords, vaSem, tag, (Async && !useCe2) ? 1U : 0U, &nextDone);
            done = nextDone;
        }

        ring[nextPut] = vaPush | ((u64)nw << 42);
        nextPut = (nextPut + 1U) % 512U;

        if (tag == 1U) *sem = 0U;
        if (Hw->TlbDirty) { GclTlbInvalidate(Hw); Hw->TlbDirty = FALSE; }
        KeMemoryBarrier();
        if (Hw->LastWindow != selUserd) {
            MmioW32(Hw, GCL_WINDOW, selUserd);
            if (MmioR32(Hw, GCL_WINDOW) != selUserd) {
                if (useCe2) Hw->Ce2Disabled = TRUE; else Hw->CeDisabled = TRUE;
                GclPublishUmState(Hw);
                ExReleaseFastMutex(&Hw->SubmitLock);
                return STATUS_DEVICE_HARDWARE_ERROR;
            }
            Hw->LastWindow = selUserd;
        }
        if (useCe2 && (Hw->Ce2Doorbell & 0x80000000U) == 0U) {
            /* One-time hardware doorbell & USERD slot calibration on first Ce2 kick */
            u32 toks[6];
            u32 uoffs[2] = { 0U, 512U };
            u32 ui, ti, found = 0U;
            u32 prevPut = Hw->Ce2Put;
            toks[0] = (rl << 16) | 1U;
            toks[1] = (rl << 16) | (Hw->Ce2Chid & 0xffffU);
            toks[2] = (rl << 16) | 0U;
            toks[3] = (rl << 16) | 2U;
            toks[4] = (Hw->Ce2Chid & 0xffffU);
            toks[5] = 1U;
            GclTlbInvalidate(Hw);
            for (ui = 0U; ui < 2U && !found; ui++) {
                u32 uo = uoffs[ui];
                MmioW32(Hw, offUserd + uo + GCL_GP_PUT, nextPut);
                (void)MmioR32(Hw, offUserd + uo + GCL_GP_PUT);
                _ReadWriteBarrier();
                for (ti = 0U; ti < 6U && !found; ti++) {
                    u32 sp;
                    MmioW32(Hw, GCL_DOORBELL, toks[ti]);
                    for (sp = 0U; sp < 4000U; sp++) {
                        if ((INT32)(*sem - tag) >= 0) {
                            Hw->Ce2UserdPa += (u64)uo;
                            Hw->Ce2Doorbell = 0x80000000U | toks[ti];
                            found = 1U;
                            break;
                        }
                        KeStallExecutionProcessor(5U);
                    }
                }
                if (!found) {
                    MmioW32(Hw, offUserd + uo + GCL_GP_PUT, prevPut);
                }
            }
            if (!found) {
                Hw->Ce2Disabled = TRUE;
                Hw->Ce2Ready = FALSE;
                GclPublishUmState(Hw);
                ExReleaseFastMutex(&Hw->SubmitLock);
                return GclHwCeCopyEx(Hw, SrcVa, DstVa, Bytes, Async, WaitGr, OutTag);
            }
        } else {
            MmioW32(Hw, offUserd + GCL_GP_PUT, nextPut);
            _ReadWriteBarrier();
            MmioW32(Hw, GCL_DOORBELL, useCe2 ? (Hw->Ce2Doorbell & 0x7FFFFFFFU) : (rl << 16));
        }
        if (useCe2) Hw->Ce2Put = nextPut; else Hw->Put = nextPut;

        if (Async) {
            if (useCe2) Hw->Ce2RingTag[ceSlot] = tag; else Hw->CeRingTag[ceSlot] = tag;
        }
        if (Async && done >= Bytes) {
            if (useCe2) {
                Hw->Ce2PendingTag = tag;
                Hw->PushInit = FALSE;
            } else {
                Hw->PendingTag = tag;
                Hw->BankTag[0] = tag;
                Hw->BankTag[1] = tag;
            }
            Hw->DataDirty = TRUE;
            if (OutTag) *OutTag = tag;
            GclPublishUmState(Hw);
            ExReleaseFastMutex(&Hw->SubmitLock);
            return STATUS_SUCCESS;
        }
        st = useCe2 ? GclWaitCe2TagLocked(Hw, tag) : GclWaitTagLocked(Hw, tag);
        if (!NT_SUCCESS(st)) {
            if (useCe2) {
                u32 gpGet = MmioR32(Hw, offUserd + GCL_GP_GET);
                u32 gpPut = MmioR32(Hw, offUserd + GCL_GP_PUT);
                Hw->VmWords[45] = 0xDEAD0000U | ((gpPut & 0xffU) << 8) | (gpGet & 0xffU);
                Hw->Ce2Disabled = TRUE;
                Hw->Ce2Ready = FALSE;
            } else {
                Hw->CeDisabled = TRUE;
                Hw->CeReady = FALSE;
            }
            GclPublishUmState(Hw);
            ExReleaseFastMutex(&Hw->SubmitLock);
            return st;
        }
        if (Async) {
            if (useCe2) Hw->Ce2RingTag[ceSlot] = 0U; else Hw->CeRingTag[ceSlot] = 0U;
        }
        if (useCe2 && Hw->Ce2PendingTag && (INT32)(tag - Hw->Ce2PendingTag) >= 0) {
            Hw->Ce2SyncedOnGrTag = tag;
            Hw->Ce2PendingTag = 0U;
        }
    }
    Hw->DataDirty = TRUE;
    GclPublishUmState(Hw);
    ExReleaseFastMutex(&Hw->SubmitLock);
    return STATUS_SUCCESS;
}
static NTSTATUS GclHwCeCopy(_Inout_ GCL_HW_CTX *Hw, _In_ ULONGLONG SrcVa, _In_ ULONGLONG DstVa, _In_ ULONGLONG Bytes)
{
    return GclHwCeCopyEx(Hw, SrcVa, DstVa, Bytes, FALSE, TRUE, NULL);
}

NTSTATUS GclHwCeCopyAsync(_Inout_ GCL_HW_CTX *Hw, _In_ ULONGLONG SrcVa, _In_ ULONGLONG DstVa, _In_ ULONGLONG Bytes, _Out_opt_ ULONG *OutTag)
{
    return GclHwCeCopyEx(Hw, SrcVa, DstVa, Bytes, TRUE, TRUE, OutTag);
}

NTSTATUS GclHwCopyVram(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONGLONG Offset,
    _In_ PVOID UserBuf,
    _In_ ULONGLONG Bytes,
    _In_ BOOLEAN IsWrite)
{
    ULONGLONG done = 0;
    NTSTATUS st = STATUS_SUCCESS;
    /* Alternate across a circular 32 MiB staging ring (PT[1..16]) so consecutive chunks never
     * share a GPU VA until wraparound, eliminating ~13x redundant GPU MMU TLB flushes. */
    const ULONG totalPages = GCL_STAGING_PT_COUNT * 512U;
    const ULONGLONG halfPages = totalPages / 2U;
    const ULONGLONG maxChunk = (halfPages - 1ULL) * GCL_PG;

    if (!Hw->HwReady || !Hw->StagingVa || !UserBuf || !Bytes) {
        return STATUS_INVALID_PARAMETER;
    }
    st = GclHwWaitPending(Hw);
    if (!NT_SUCCESS(st)) return st;

    /* Fast zero-MDL / zero-TLB-invalidate path for small copies (<= 64 KiB) via permanently mapped
     * PDE0[19] (GCL_CODE_ARENA_STAGE_VA -> Hw->CodeArenaBuf[0]). Eliminates ~1 ms MDL + double-TLB stall! */
    if (Bytes <= (64ULL * 1024ULL) && Hw->CodeArenaVidPa && Hw->CodeArenaBuf[0].Cpu && Hw->CodeArenaStagePt.Cpu) {
        BOOLEAN useCe = (Hw->CeReady && !Hw->CeDisabled);
        ULONGLONG copyLen = useCe ? Bytes : (Bytes & ~15ULL);
        if (copyLen == 0ULL) return STATUS_INVALID_PARAMETER;
        {
            ULONGLONG srcVa = IsWrite ? GCL_CODE_ARENA_STAGE_VA : (GpuVa + Offset);
            ULONGLONG dstVa = IsWrite ? (GpuVa + Offset) : GCL_CODE_ARENA_STAGE_VA;
            if (IsWrite) {
                __try {
                    ProbeForRead(UserBuf, (SIZE_T)copyLen, 1);
                    RtlCopyMemory(Hw->CodeArenaBuf[0].Cpu, UserBuf, (SIZE_T)copyLen);
                } __except (EXCEPTION_EXECUTE_HANDLER) {
                    return STATUS_ACCESS_VIOLATION;
                }
                KeMemoryBarrier();
            }
            if (useCe) {
                st = GclHwCeCopy(Hw, srcVa, dstVa, copyLen);
                if (!NT_SUCCESS(st)) {
                    /* Automatic fallback to SM copy kernel if CE failed */
                    useCe = FALSE;
                    copyLen = Bytes & ~15ULL;
                    if (copyLen == 0ULL) return st;
                }
            }
            if (!useCe) {
                GCL6_LAUNCH_EX *copyEx = (GCL6_LAUNCH_EX *)ExAllocatePool2(
                    POOL_FLAG_NON_PAGED, sizeof(GCL6_LAUNCH_EX), 'xCpG');
                ULONGLONG nVec = copyLen / 16ULL;
                ULONG blocks = (ULONG)((nVec + 255ULL) / 256ULL);
                UINT32 n32 = (UINT32)nVec;
                if (!copyEx) return STATUS_INSUFFICIENT_RESOURCES;
                if (blocks == 0U) blocks = 1U;
                if (blocks > 4096U) blocks = 4096U;
                copyEx->magic = GCL6_MAGIC;
                copyEx->grid[0] = blocks; copyEx->grid[1] = 1U; copyEx->grid[2] = 1U;
                copyEx->block[0] = 256U; copyEx->block[1] = 1U; copyEx->block[2] = 1U;
                copyEx->regs = GCL_COPY_U4_REGS;
                copyEx->param_bytes = 20U;
                RtlCopyMemory(copyEx->params + 0, &srcVa, 8);
                RtlCopyMemory(copyEx->params + 8, &dstVa, 8);
                RtlCopyMemory(copyEx->params + 16, &n32, 4);
                if (IsWrite) Hw->DataDirty = TRUE;
                KeMemoryBarrier();
                st = GclLaunchCopyKernel(Hw, copyEx);
                ExFreePoolWithTag(copyEx, 'xCpG');
                if (!NT_SUCCESS(st)) return st;
            }
            if (!IsWrite) {
                KeMemoryBarrier();
                __try {
                    ProbeForWrite(UserBuf, (SIZE_T)copyLen, 1);
                    RtlCopyMemory(UserBuf, Hw->CodeArenaBuf[0].Cpu, (SIZE_T)copyLen);
                } __except (EXCEPTION_EXECUTE_HANDLER) {
                    return STATUS_ACCESS_VIOLATION;
                }
            } else {
                Hw->DataDirty = TRUE;
                GclPublishUmState(Hw);
            }
            return STATUS_SUCCESS;
        }
    }

    /* Double-buffered pipelined MDL -> PT[1..16] -> Async Ce2 DMA staging!
     * Overlaps OS MmProbeAndLockPages/MmUnlockPages + PTE mapping of chunk k+1
     * directly behind PCIe Gen4 DMA of chunk k using alternating 16 MiB ring halves. */
    {
        BOOLEAN useCePipe = (Hw->Ce2Ready && !Hw->Ce2Disabled && Hw->Ce2RingBuf.Cpu != NULL && Hw->Ce2UserdPa != 0ULL && Bytes >= (2ULL * 1024ULL * 1024ULL));
        PMDL prevMdl = NULL;
        ULONG prevTag = 0U;
        ULONGLONG halfIdx = 0ULL;
        const ULONGLONG pipeChunk = (Bytes >= (16ULL * 1024ULL * 1024ULL) && useCePipe) ? (8ULL * 1024ULL * 1024ULL) : maxChunk;
        (void)pipeChunk;

        while (done < Bytes) {
            ULONGLONG rem = Bytes - done;
            const ULONGLONG effMax = useCePipe ? ((done == 0ULL) ? ((Bytes <= (8ULL * 1024ULL * 1024ULL)) ? (524288ULL) : (1048576ULL)) : (4194304ULL)) : maxChunk; ULONGLONG chunk = (rem > effMax) ? effMax : rem;
            BOOLEAN useCe = (Hw->CeReady && !Hw->CeDisabled);
            ULONGLONG xferBytes = useCe ? chunk : (chunk & ~15ULL);
            PUCHAR uptr = (PUCHAR)UserBuf + done;
            ULONG pageOff = (ULONG)((ULONG_PTR)uptr & (GCL_PG - 1ULL));
            ULONG nPages = (ULONG)((pageOff + xferBytes + GCL_PG - 1ULL) / GCL_PG);
            PMDL mdl = NULL;
            BOOLEAN locked = FALSE;

            if (xferBytes == 0 || nPages > halfPages) {
                st = STATUS_INVALID_PARAMETER;
                break;
            }

            mdl = IoAllocateMdl(uptr, (ULONG)xferBytes, FALSE, FALSE, NULL);
            if (!mdl) { st = STATUS_INSUFFICIENT_RESOURCES; break; }

            __try {
                MmProbeAndLockPages(mdl, UserMode, IsWrite ? IoReadAccess : IoWriteAccess);
                locked = TRUE;
            } __except (EXCEPTION_EXECUTE_HANDLER) {
                IoFreeMdl(mdl);
                st = STATUS_ACCESS_VIOLATION;
                break;
            }

            {
                PPFN_NUMBER pfns = MmGetMdlPfnArray(mdl);
                ULONG i;
                ULONGLONG baseSlot;
                ULONGLONG hostVa;
                ULONGLONG srcVa;
                ULONGLONG dstVa;

                ExAcquireFastMutex(&Hw->SubmitLock);
                if (useCePipe) {
                    /* Alternate strictly between lower half (0..halfPages) and upper half (halfPages..totalPages)
                     * so chunk k+1 never aliases chunk k's in-flight GPU VA. */
                    baseSlot = (halfIdx & 1ULL) * halfPages;
                    halfIdx++;
                } else {
                    if (Hw->StagingCursor + nPages > totalPages) {
                        Hw->StagingCursor = 0U;
                    }
                    baseSlot = Hw->StagingCursor;
                    Hw->StagingCursor += nPages;
                }
                for (i = 0; i < nPages; i++) {
                    ULONG slot = (ULONG)baseSlot + i;
                    ULONG ptIdx = GCL_STAGING_PT_START + (slot / 512U);
                    ((u64 *)Hw->UserPts[ptIdx].Cpu)[slot % 512U] = GclMakePteSys((u64)pfns[i] << 12);
                }
                if (IsWrite) Hw->DataDirty = TRUE;
                GclTlbInvalidate(Hw);
                Hw->TlbDirty = FALSE;
                GclPublishUmState(Hw);
                KeMemoryBarrier();
                ExReleaseFastMutex(&Hw->SubmitLock);

                hostVa = GCL_STAGING_VA_BASE + baseSlot * GCL_PG + (ULONGLONG)pageOff;
                srcVa = IsWrite ? hostVa : (GpuVa + Offset + done);
                dstVa = IsWrite ? (GpuVa + Offset + done) : hostVa;

                PMDL unlockMdl = NULL;
                if (prevMdl && prevTag && (useCePipe && useCe)) {
                    /* Wait for previous chunk after locking & mapping next chunk, and defer unlock
                     * until after kicking next chunk's async DMA so MmUnlockPages overlaps PCIe! */
                    ExAcquireFastMutex(&Hw->SubmitLock);
                    st = GclWaitCe2TagLocked(Hw, prevTag);
                    if (NT_SUCCESS(st) && Hw->Ce2PendingTag && (INT32)(prevTag - Hw->Ce2PendingTag) >= 0) {
                        Hw->Ce2SyncedOnGrTag = prevTag;
                        Hw->Ce2PendingTag = 0U;
                    }
                    ExReleaseFastMutex(&Hw->SubmitLock);
                    unlockMdl = prevMdl;
                    prevMdl = NULL;
                    prevTag = 0U;
                    if (!NT_SUCCESS(st)) {
                        MmUnlockPages(unlockMdl);
                        IoFreeMdl(unlockMdl);
                        MmUnlockPages(mdl);
                        IoFreeMdl(mdl);
                        break;
                    }
                } else if (prevMdl && prevTag) {
                    ExAcquireFastMutex(&Hw->SubmitLock);
                    (void)GclWaitCe2TagLocked(Hw, prevTag);
                    ExReleaseFastMutex(&Hw->SubmitLock);
                    MmUnlockPages(prevMdl);
                    IoFreeMdl(prevMdl);
                    prevMdl = NULL;
                    prevTag = 0U;
                }
                if (useCePipe && useCe) {
                    {
                        ULONG curTag = 0U;
                        st = GclHwCeCopyEx(Hw, srcVa, dstVa, xferBytes, TRUE, TRUE, &curTag);
                        if (unlockMdl) {
                            MmUnlockPages(unlockMdl);
                            IoFreeMdl(unlockMdl);
                            unlockMdl = NULL;
                        }
                        if (NT_SUCCESS(st) && curTag != 0U) {
                            prevMdl = mdl;
                            prevTag = curTag;
                            done += xferBytes;
                            continue;
                        }
                        /* Fallback to synchronous CE if async kick failed */
                        useCePipe = FALSE;
                    }
                }
                if (unlockMdl) {
                    MmUnlockPages(unlockMdl);
                    IoFreeMdl(unlockMdl);
                    unlockMdl = NULL;
                }

                if (useCe) {
                    st = GclHwCeCopy(Hw, srcVa, dstVa, xferBytes);
                    if (!NT_SUCCESS(st)) {
                        useCe = FALSE;
                        xferBytes = chunk & ~15ULL;
                    }
                }
                if (!useCe) {
                    ULONGLONG nVec = xferBytes / 16ULL;
                    ULONG blocks = (ULONG)((nVec + 255ULL) / 256ULL);
                    UINT32 n32 = (UINT32)nVec;
                    if (xferBytes == 0ULL) {
                        st = STATUS_INVALID_PARAMETER;
                    } else {
                        GCL6_LAUNCH_EX *copyEx = (GCL6_LAUNCH_EX *)ExAllocatePool2(
                            POOL_FLAG_NON_PAGED, sizeof(GCL6_LAUNCH_EX), 'xCpG');
                        if (!copyEx) {
                            st = STATUS_INSUFFICIENT_RESOURCES;
                        } else {
                            if (blocks > 656U) blocks = 656U;
                            if (blocks == 0U) blocks = 1U;
                            copyEx->magic = GCL6_MAGIC;
                            copyEx->grid[0] = blocks; copyEx->grid[1] = 1U; copyEx->grid[2] = 1U;
                            copyEx->block[0] = 256U; copyEx->block[1] = 1U; copyEx->block[2] = 1U;
                            copyEx->regs = GCL_COPY_U4_REGS;
                            copyEx->param_bytes = 20U;
                            RtlCopyMemory(copyEx->params + 0, &srcVa, 8);
                            RtlCopyMemory(copyEx->params + 8, &dstVa, 8);
                            RtlCopyMemory(copyEx->params + 16, &n32, 4);
                            st = GclLaunchCopyKernel(Hw, copyEx);
                            ExFreePoolWithTag(copyEx, 'xCpG');
                        }
                    }
                }
            }

            if (locked) MmUnlockPages(mdl);
            IoFreeMdl(mdl);
            if (!NT_SUCCESS(st)) break;
            done += xferBytes;
        }

        /* Guaranteed drain + unlock for last in-flight pipelined chunk (even on error path!) */
        if (prevMdl) {
            NTSTATUS wst = STATUS_SUCCESS;
            if (prevTag) {
                ExAcquireFastMutex(&Hw->SubmitLock);
                wst = GclWaitCe2TagLocked(Hw, prevTag);
                if (NT_SUCCESS(wst) && Hw->Ce2PendingTag && (INT32)(prevTag - Hw->Ce2PendingTag) >= 0) {
                    Hw->Ce2SyncedOnGrTag = prevTag;
                    Hw->Ce2PendingTag = 0U;
                }
                ExReleaseFastMutex(&Hw->SubmitLock);
            }
            MmUnlockPages(prevMdl);
            IoFreeMdl(prevMdl);
            if (NT_SUCCESS(st) && !NT_SUCCESS(wst)) st = wst;
        }
        if (!NT_SUCCESS(st)) return st;
    }
    if (IsWrite) {
        Hw->DataDirty = TRUE;
        GclPublishUmState(Hw);
    }
    return STATUS_SUCCESS;
}

NTSTATUS GclHwUnmapPages(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG GpuVa,
    _In_ ULONG PageCount)
{
    ULONG startPage, i;
    NTSTATUS wst;

    if (!PageCount || GpuVa < GCL_USER_VA_BASE) return STATUS_SUCCESS;
    startPage = (ULONG)((GpuVa - GCL_USER_VA_BASE) / GCL_PG);
    if (startPage < GCL_USER_POOL_START_PAGE || PageCount > GCL_MAX_USER_PAGES ||
        startPage > GCL_MAX_USER_PAGES - PageCount) return STATUS_INVALID_PARAMETER;

    wst = GclHwWaitPending(Hw);
    if (!NT_SUCCESS(wst)) return wst;
    ExAcquireFastMutex(&Hw->SubmitLock);
    if (!Hw->HwReady) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        return STATUS_DEVICE_NOT_READY;
    }

    /* Clear PTEs so stale DMA cannot hit freed memory */
    for (i = 0; i < PageCount; i++) {
        ULONG slot = startPage + i;
        ULONG ptIdx = slot / 512U;
        if (Hw->UserPts[ptIdx].Cpu) {
            ((u64 *)Hw->UserPts[ptIdx].Cpu)[slot % 512U] = 0ULL;
        }
    }
    if (Hw->TotalMappedPages >= PageCount) Hw->TotalMappedPages -= PageCount;
    Hw->DataDirty = TRUE;
    KeMemoryBarrier();
    GclTlbInvalidate(Hw);
    Hw->TlbDirty = FALSE;
    GclPublishUmState(Hw);

    /* Insert back into free-list with full 3-way left/right neighbor coalescing */
    gcl_rs_va_span_return_coalesced(Hw->FreeSpans, GCL_MAX_VA_SPANS, startPage, PageCount);
    ExReleaseFastMutex(&Hw->SubmitLock);
    return STATUS_SUCCESS;
}

ULONGLONG GclHwQueryFreeVram(_Inout_ GCL_HW_CTX *Hw)
{
    ULONGLONG pages;
    if (!Hw->VramReady) return 0ULL;
    ExAcquireFastMutex(&Hw->SubmitLock);
    pages = gcl_rs_span_total_free_pages(Hw->VramSpans, GCL_MAX_VRAM_SPANS);
    ExReleaseFastMutex(&Hw->SubmitLock);
    return pages * GCL_PG;
}

NTSTATUS GclHwEnsureCopyCode(_Inout_ GCL_HW_CTX *Hw)
{
    GCL6_LAUNCH_EX *copyEx;
    ULONGLONG srcVa = GCL_CODE_ARENA_STAGE_VA;
    ULONGLONG dstVa = GCL_COPY_EXT_VA;
    ULONG aligned = (GCL_COPY_U4_BYTES + 255U) & ~255U;
    UINT32 nVec = (UINT32)(aligned / 16U);
    NTSTATUS st;
    if (!GclIsAmpereSm86(Hw->Boot0)) {
        Hw->CopyCodeReady = FALSE;
        return STATUS_NOT_SUPPORTED;
    }
    if (Hw->CopyCodeReady) return STATUS_SUCCESS;
    if (!Hw->CodeArenaVidPa || !Hw->CodeArenaBuf[0].Cpu || !Hw->CodeArenaStagePt.Cpu || aligned > 65536U) {
        return STATUS_NOT_SUPPORTED;
    }
    copyEx = (GCL6_LAUNCH_EX *)ExAllocatePool2(
        POOL_FLAG_NON_PAGED, sizeof(GCL6_LAUNCH_EX), 'xCpG');
    if (!copyEx) return STATUS_INSUFFICIENT_RESOURCES;
    RtlZeroMemory(Hw->CodeArenaBuf[0].Cpu, aligned);
    RtlCopyMemory(Hw->CodeArenaBuf[0].Cpu, g_GclCopyU4Sass, GCL_COPY_U4_BYTES);
    KeMemoryBarrier();
    copyEx->magic = GCL6_MAGIC;
    copyEx->grid[0] = (ULONG)((nVec + 255U) / 256U);
    if (!copyEx->grid[0]) copyEx->grid[0] = 1U;
    copyEx->grid[1] = 1U; copyEx->grid[2] = 1U;
    copyEx->block[0] = 256U; copyEx->block[1] = 1U; copyEx->block[2] = 1U;
    copyEx->regs = GCL_COPY_U4_REGS;
    copyEx->param_bytes = 20U;
    RtlCopyMemory(copyEx->params + 0, &srcVa, 8);
    RtlCopyMemory(copyEx->params + 8, &dstVa, 8);
    RtlCopyMemory(copyEx->params + 16, &nVec, 4);
    st = GclHwSubmitBatch(Hw, copyEx, 1U, g_GclCopyU4Sass, GCL_COPY_U4_BYTES, NULL, 0U);
    if (NT_SUCCESS(st)) {
        ULONG aligned2 = (GCL_COPY2D_BYTES + 255U) & ~255U;
        UINT32 nVec2 = (UINT32)(aligned2 / 16U);
        ULONGLONG dst2 = GCL_COPY2D_EXT_VA;
        if (aligned2 <= 32768U) {
            RtlZeroMemory(Hw->CodeArenaBuf[0].Cpu, aligned2);
            RtlCopyMemory(Hw->CodeArenaBuf[0].Cpu, g_GclCopy2DSass, GCL_COPY2D_BYTES);
            KeMemoryBarrier();
            copyEx->grid[0] = (ULONG)((nVec2 + 255U) / 256U);
            if (!copyEx->grid[0]) copyEx->grid[0] = 1U;
            RtlCopyMemory(copyEx->params + 0, &srcVa, 8);
            RtlCopyMemory(copyEx->params + 8, &dst2, 8);
            RtlCopyMemory(copyEx->params + 16, &nVec2, 4);
            st = GclHwSubmitBatch(Hw, copyEx, 1U, g_GclCopyU4Sass, GCL_COPY_U4_BYTES, NULL, 0U);
        } else {
            st = STATUS_NOT_SUPPORTED;
        }
    }
    ExFreePoolWithTag(copyEx, 'xCpG');
    if (NT_SUCCESS(st)) {
        Hw->CopyCodeReady = TRUE;
        Hw->DataDirty = TRUE;
    }
    return st;
}

ULONG GclHwCopyRegs(VOID) { return GCL_COPY_U4_REGS; }
ULONG GclHwCopy2DRegs(VOID) { return GCL_COPY2D_REGS; }

static NTSTATUS GclLaunchCopyKernel(_Inout_ GCL_HW_CTX *Hw, _In_ const GCL6_LAUNCH_EX *CopyEx)
{
    if (!GclIsAmpereSm86(Hw->Boot0)) {
        return STATUS_NOT_SUPPORTED;
    }
    if (Hw->CodeArenaVidPa && NT_SUCCESS(GclHwEnsureCopyCode(Hw))) {
        GCL_BATCH_META m;
        RtlZeroMemory(&m, sizeof(m));
        m.CodeVa = GCL_COPY_EXT_VA;
        return GclHwSubmitBatchMeta(Hw, CopyEx, &m, 1U);
    }
    return GclHwSubmitBatch(Hw, CopyEx, 1U, g_GclCopyU4Sass, GCL_COPY_U4_BYTES, NULL, 0U);
}

NTSTATUS GclHwCeCopyBatch(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_(Count) const GCL6_D2D_ITEM *Items,
    _In_ ULONG Count)
{
    BOOLEAN useCe2 = (Hw->Ce2Ready && !Hw->Ce2Disabled && Hw->Ce2RingBuf.Cpu != NULL && Hw->Ce2UserdPa != 0ULL);
    volatile u32 *sem;
    u64 *ring;
    u32 *push;
    u64 vaPush, vaSem, paUserd;
    u32 selUserd, offUserd, rl;
    ULONG idx = 0U;
    NTSTATUS st = STATUS_SUCCESS;

    if (!Hw->HwReady || (!useCe2 && (!Hw->CeReady || Hw->CeDisabled)) || !Items || !Count) {
        return STATUS_NOT_SUPPORTED;
    }
    sem = useCe2 ? (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380) : (volatile u32 *)Hw->KernelSemBuf.Cpu;
    ring = useCe2 ? (u64 *)Hw->Ce2RingBuf.Cpu : (u64 *)(Hw->ImageBuf.Cpu + 5U * GCL_PG);
    push = (u32 *)(Hw->KernelPushBuf.Cpu + 18U * GCL_PG);
    vaPush = GCL_CTRL_VA_BASE + 226ULL * GCL_PG;
    vaSem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG + (useCe2 ? 0x380ULL : 0ULL);
    paUserd = useCe2 ? Hw->Ce2UserdPa : Hw->ApAddr[1];
    selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
    offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
    rl = useCe2 ? Hw->Ce2Runlist : Hw->Runlist;

    ExAcquireFastMutex(&Hw->SubmitLock);
    GclSyncFromUmState(Hw);
    if (Hw->PendingTag || Hw->Ce2PendingTag) {
        st = GclWaitPendingLocked(Hw);
        if (!NT_SUCCESS(st)) {
            ExReleaseFastMutex(&Hw->SubmitLock);
            return st;
        }
    }
    if (useCe2 && (Hw->Ce2Doorbell & 0x80000000U) == 0U) {
        while (idx < Count && !(Items[idx].SrcVa && Items[idx].DstVa && Items[idx].Len)) idx++;
        if (idx >= Count) {
            ExReleaseFastMutex(&Hw->SubmitLock);
            return STATUS_SUCCESS;
        }
        ExReleaseFastMutex(&Hw->SubmitLock);
        st = GclHwCeCopy(Hw, Items[idx].SrcVa, Items[idx].DstVa, Items[idx].Len);
        if (!NT_SUCCESS(st)) return st;
        idx++;
        if (idx >= Count) return STATUS_SUCCESS;
        ExAcquireFastMutex(&Hw->SubmitLock);
        GclSyncFromUmState(Hw);
        if (Hw->PendingTag || Hw->Ce2PendingTag) {
            st = GclWaitPendingLocked(Hw);
            if (!NT_SUCCESS(st)) {
                ExReleaseFastMutex(&Hw->SubmitLock);
                return st;
            }
        }
        useCe2 = (Hw->Ce2Ready && !Hw->Ce2Disabled && Hw->Ce2RingBuf.Cpu != NULL && (Hw->Ce2Doorbell & 0x80000000U) != 0U);
        if (!useCe2) {
            ExReleaseFastMutex(&Hw->SubmitLock);
            while (idx < Count) {
                st = GclHwCeCopy(Hw, Items[idx].SrcVa, Items[idx].DstVa, Items[idx].Len);
                if (!NT_SUCCESS(st)) return st;
                idx++;
            }
            return STATUS_SUCCESS;
        }
        paUserd = Hw->Ce2UserdPa;
        selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
        offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
    }

    if (Hw->TlbDirty) { GclTlbInvalidate(Hw); Hw->TlbDirty = FALSE; }
    if (Hw->LastWindow != selUserd) {
        MmioW32(Hw, GCL_WINDOW, selUserd);
        if (MmioR32(Hw, GCL_WINDOW) != selUserd) {
            ExReleaseFastMutex(&Hw->SubmitLock);
            return STATUS_DEVICE_HARDWARE_ERROR;
        }
        Hw->LastWindow = selUserd;
    }

    while (idx < Count) {
        ULONG nw = 0U;
        u32 tag, nextPut;
        if (useCe2) {
            tag = ++Hw->Ce2NextTag;
            nextPut = Hw->Ce2Put;
            if (!tag) {
                if (Hw->Ce2PendingTag) {
                    st = GclWaitCe2TagLocked(Hw, Hw->Ce2PendingTag);
                    if (!NT_SUCCESS(st)) {
                        Hw->Ce2Disabled = TRUE;
                        Hw->Ce2Ready = FALSE;
                        GclPublishUmState(Hw);
                        ExReleaseFastMutex(&Hw->SubmitLock);
                        return st;
                    }
                    Hw->Ce2PendingTag = 0U;
                }
                Hw->Ce2SyncedOnGrTag = 0U;
                tag = ++Hw->Ce2NextTag;
                *sem = 0U;
                if (Hw->KernelSemBuf.Cpu) {
                    volatile u32 *umState = (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x100);
                    umState[17] = 0U;
                    umState[18] = 0U;
                    KeMemoryBarrier();
                }
            }
        } else {
            tag = ++Hw->NextTag;
            nextPut = Hw->Put;
            if (!tag) { tag = ++Hw->NextTag; *sem = 0U; }
        }
        {
            u32 nextIdx = idx;
            nw = (ULONG)gcl_hw_emit_ce_batch(
                push, 1024U, Hw->CopyClass, Items, Count, idx, 1020U, vaSem, tag, &nextIdx);
            idx = (ULONG)nextIdx;
        }
        ring[nextPut] = vaPush | ((u64)nw << 42);
        nextPut = (nextPut + 1U) % 512U;
        if (tag == 1U) *sem = 0U;
        KeMemoryBarrier();
        MmioW32(Hw, offUserd + GCL_GP_PUT, nextPut);
        _ReadWriteBarrier();
        MmioW32(Hw, GCL_DOORBELL, useCe2 ? (Hw->Ce2Doorbell & 0x7FFFFFFFU) : (rl << 16));
        if (useCe2) Hw->Ce2Put = nextPut; else Hw->Put = nextPut;
        st = useCe2 ? GclWaitCe2TagLocked(Hw, tag) : GclWaitTagLocked(Hw, tag);
        if (!NT_SUCCESS(st)) {
            if (useCe2) {
                u32 gpGet = MmioR32(Hw, offUserd + GCL_GP_GET);
                u32 gpPut = MmioR32(Hw, offUserd + GCL_GP_PUT);
                Hw->VmWords[45] = 0xDEAD0000U | ((gpPut & 0xffU) << 8) | (gpGet & 0xffU);
                Hw->Ce2Disabled = TRUE;
                Hw->Ce2Ready = FALSE;
            } else {
                GclCaptureHangDiag(Hw, tag, *sem);
                Hw->CeDisabled = TRUE;
                Hw->CeReady = FALSE;
            }
            GclPublishUmState(Hw);
            break;
        }
        if (useCe2 && Hw->Ce2PendingTag && (INT32)(tag - Hw->Ce2PendingTag) >= 0) {
            Hw->Ce2SyncedOnGrTag = tag;
            Hw->Ce2PendingTag = 0U;
        }
    }
    if (NT_SUCCESS(st)) {
        Hw->DataDirty = TRUE;
        GclPublishUmState(Hw);
    }
    ExReleaseFastMutex(&Hw->SubmitLock);
    return st;
}

NTSTATUS GclHwCeCopy2D(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ const GCL6_D2D_2D *Desc,
    _In_ BOOLEAN Async)
{
    BOOLEAN useCe2 = (Hw->Ce2Ready && !Hw->Ce2Disabled && Hw->Ce2RingBuf.Cpu != NULL && Hw->Ce2UserdPa != 0ULL);
    volatile u32 *sem;
    u64 *ring;
    u32 *push;
    u64 vaPush, vaSem, paUserd;
    u32 selUserd, offUserd, rl, tag, nextPut;
    ULONG nw = 0U, ceSlot = 0U;
    NTSTATUS st = STATUS_SUCCESS;

    GCL6_D2D_2D d;
    if (!Hw->HwReady || (!useCe2 && (!Hw->CeReady || Hw->CeDisabled)) || !Desc ||
        !Desc->SrcVa || !Desc->DstVa || !Desc->WidthInBytes || !Desc->Height ||
        Desc->SrcPitch > 0x7fffffffU || Desc->DstPitch > 0x7fffffffU ||
        Desc->WidthInBytes > Desc->SrcPitch || Desc->WidthInBytes > Desc->DstPitch) {
        return STATUS_INVALID_PARAMETER;
    }
    d = *Desc;
    sem = useCe2 ? (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380) : (volatile u32 *)Hw->KernelSemBuf.Cpu;
    ring = useCe2 ? (u64 *)Hw->Ce2RingBuf.Cpu : (u64 *)(Hw->ImageBuf.Cpu + 5U * GCL_PG);
    vaSem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG + (useCe2 ? 0x380ULL : 0ULL);
    paUserd = useCe2 ? Hw->Ce2UserdPa : Hw->ApAddr[1];
    selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
    offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
    rl = useCe2 ? Hw->Ce2Runlist : Hw->Runlist;

    ExAcquireFastMutex(&Hw->SubmitLock);
    GclSyncFromUmState(Hw);
    if (useCe2 && (Hw->Ce2Doorbell & 0x80000000U) == 0U) {
        ExReleaseFastMutex(&Hw->SubmitLock);
        st = GclHwCeCopy(Hw, d.SrcVa, d.DstVa, d.WidthInBytes);
        if (!NT_SUCCESS(st)) return st;
        if (d.Height == 1U) return STATUS_SUCCESS;
        d.SrcVa += d.SrcPitch;
        d.DstVa += d.DstPitch;
        d.Height -= 1U;
        useCe2 = (Hw->Ce2Ready && !Hw->Ce2Disabled && Hw->Ce2RingBuf.Cpu != NULL && (Hw->Ce2Doorbell & 0x80000000U) != 0U);
        if (!useCe2 && (!Hw->CeReady || Hw->CeDisabled)) return STATUS_NOT_SUPPORTED;
        sem = useCe2 ? (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380) : (volatile u32 *)Hw->KernelSemBuf.Cpu;
        ring = useCe2 ? (u64 *)Hw->Ce2RingBuf.Cpu : (u64 *)(Hw->ImageBuf.Cpu + 5U * GCL_PG);
        vaSem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG + (useCe2 ? 0x380ULL : 0ULL);
        paUserd = useCe2 ? Hw->Ce2UserdPa : Hw->ApAddr[1];
        selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
        offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
        rl = useCe2 ? Hw->Ce2Runlist : Hw->Runlist;
        ExAcquireFastMutex(&Hw->SubmitLock);
        GclSyncFromUmState(Hw);
    }
    if (Hw->PendingTag) {
        /* If GR0 may still be producing SrcVa, wait for GR0 before CE reads SrcVa */
        st = GclWaitTagLocked(Hw, Hw->PendingTag);
        if (!NT_SUCCESS(st)) { ExReleaseFastMutex(&Hw->SubmitLock); return st; }
        Hw->PendingTag = 0U;
        Hw->BankTag[0] = 0U;
        Hw->BankTag[1] = 0U;
    }
    if (!Async && Hw->Ce2PendingTag) {
        st = GclWaitCe2TagLocked(Hw, Hw->Ce2PendingTag);
        if (!NT_SUCCESS(st)) { ExReleaseFastMutex(&Hw->SubmitLock); return st; }
        Hw->Ce2SyncedOnGrTag = Hw->Ce2PendingTag;
        Hw->Ce2PendingTag = 0U;
    }
    if (Async) {
        if (useCe2) {
            ceSlot = Hw->Ce2RingIdx & 255U;
            Hw->Ce2RingIdx = (ceSlot + 1U) & 255U;
            if (Hw->Ce2RingTag[ceSlot]) {
                st = GclWaitCe2TagLocked(Hw, Hw->Ce2RingTag[ceSlot]);
                if (!NT_SUCCESS(st)) { ExReleaseFastMutex(&Hw->SubmitLock); return st; }
            }
        } else {
            ceSlot = Hw->CeRingIdx & 255U;
            Hw->CeRingIdx = (ceSlot + 1U) & 255U;
            if (Hw->CeRingTag[ceSlot]) {
                st = GclWaitTagLocked(Hw, Hw->CeRingTag[ceSlot]);
                if (!NT_SUCCESS(st)) { ExReleaseFastMutex(&Hw->SubmitLock); return st; }
            }
        }
        push = (u32 *)(Hw->KernelPushBuf.Cpu + 2U * GCL_PG + (SIZE_T)ceSlot * 256U);
        vaPush = GCL_CTRL_VA_BASE + 210ULL * GCL_PG + (u64)ceSlot * 256ULL;
    } else {
        push = (u32 *)(Hw->KernelPushBuf.Cpu + 18U * GCL_PG);
        vaPush = GCL_CTRL_VA_BASE + 226ULL * GCL_PG;
    }
    if (useCe2) {
        tag = ++Hw->Ce2NextTag;
        nextPut = Hw->Ce2Put;
        if (!tag) {
            if (Hw->Ce2PendingTag) {
                st = GclWaitCe2TagLocked(Hw, Hw->Ce2PendingTag);
                if (!NT_SUCCESS(st)) {
                    Hw->Ce2Disabled = TRUE;
                    Hw->Ce2Ready = FALSE;
                    GclPublishUmState(Hw);
                    ExReleaseFastMutex(&Hw->SubmitLock);
                    return st;
                }
                Hw->Ce2PendingTag = 0U;
            }
            Hw->Ce2SyncedOnGrTag = 0U;
            tag = ++Hw->Ce2NextTag;
            *sem = 0U;
            if (Hw->KernelSemBuf.Cpu) {
                volatile u32 *umState = (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x100);
                umState[17] = 0U;
                umState[18] = 0U;
                KeMemoryBarrier();
            }
        }
    } else {
        tag = ++Hw->NextTag;
        nextPut = Hw->Put;
        if (!tag) { tag = ++Hw->NextTag; *sem = 0U; }
    }
    nw = (ULONG)gcl_hw_emit_ce_copy2d(
        push, 64U, Hw->CopyClass, d.SrcVa, d.DstVa, d.SrcPitch, d.DstPitch,
        d.WidthInBytes, d.Height, vaSem, tag);
    ring[nextPut] = vaPush | ((u64)nw << 42);
    nextPut = (nextPut + 1U) % 512U;
    if (tag == 1U) *sem = 0U;
    if (Hw->TlbDirty) { GclTlbInvalidate(Hw); Hw->TlbDirty = FALSE; }
    KeMemoryBarrier();
    if (Hw->LastWindow != selUserd) {
        MmioW32(Hw, GCL_WINDOW, selUserd);
        if (MmioR32(Hw, GCL_WINDOW) != selUserd) {
            ExReleaseFastMutex(&Hw->SubmitLock);
            return STATUS_DEVICE_HARDWARE_ERROR;
        }
        Hw->LastWindow = selUserd;
    }
    MmioW32(Hw, offUserd + GCL_GP_PUT, nextPut);
    _ReadWriteBarrier();
    MmioW32(Hw, GCL_DOORBELL, useCe2 ? (Hw->Ce2Doorbell & 0x7FFFFFFFU) : (rl << 16));
    if (useCe2) Hw->Ce2Put = nextPut; else Hw->Put = nextPut;
    if (Async) {
        if (useCe2) {
            Hw->Ce2RingTag[ceSlot] = tag;
            Hw->Ce2PendingTag = tag;
        } else {
            Hw->CeRingTag[ceSlot] = tag;
            Hw->PendingTag = tag;
            Hw->BankTag[0] = tag;
            Hw->BankTag[1] = tag;
        }
    } else {
        st = useCe2 ? GclWaitCe2TagLocked(Hw, tag) : GclWaitTagLocked(Hw, tag);
        if (!NT_SUCCESS(st)) {
            if (useCe2) {
                GclCaptureHangDiag(Hw, tag, *sem);
                Hw->Ce2Disabled = TRUE;
                Hw->Ce2Ready = FALSE;
                Hw->Ce2PendingTag = 0U;
            }
            GclPublishUmState(Hw);
        } else if (useCe2 && Hw->Ce2PendingTag && (INT32)(tag - Hw->Ce2PendingTag) >= 0) {
            Hw->Ce2SyncedOnGrTag = tag;
            Hw->Ce2PendingTag = 0U;
        }
    }
    if (NT_SUCCESS(st)) {
        Hw->DataDirty = TRUE;
        GclPublishUmState(Hw);
    }
    ExReleaseFastMutex(&Hw->SubmitLock);
    return st;
}

NTSTATUS GclHwCopyD2DEx(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SrcVa,
    _In_ ULONGLONG DstVa,
    _In_ ULONGLONG Bytes,
    _In_ BOOLEAN PreferCe)
{
    ULONGLONG vecBytes = Bytes & ~15ULL;
    GCL6_LAUNCH_EX *copyEx;
    ULONGLONG nVec;
    ULONG blocks;
    UINT32 n32;

    if (!Hw->HwReady || !SrcVa || !DstVa || !Bytes) {
        return STATUS_INVALID_PARAMETER;
    }
    /* Use hardware Copy Engine (NVC7B5) for PCIe/UVA transfers, small D2D (<= 256 KiB),
     * any unaligned/1-byte transfer, or non-sm_86 GPUs where embedded sm_86 copy SASS
     * is incompatible; keep SM copy kernel for large 16B-aligned VRAM D2D on sm_86 (858 GB/s). */
    if (Hw->CeReady && !Hw->CeDisabled &&
        (PreferCe || !GclIsAmpereSm86(Hw->Boot0) || Bytes <= (256ULL * 1024ULL) || ((SrcVa | DstVa | Bytes) & 15ULL) != 0ULL)) {
        NTSTATUS cst = GclHwCeCopy(Hw, SrcVa, DstVa, Bytes);
        if (NT_SUCCESS(cst)) {
            Hw->DataDirty = TRUE;
            GclPublishUmState(Hw);
            return STATUS_SUCCESS;
        }
        /* Fallback to SM copy kernel if CE failed and transfer is 16B-compatible */
    }
    if (!GclIsAmpereSm86(Hw->Boot0)) {
        return STATUS_NOT_SUPPORTED;
    }
    if (!vecBytes) {
        return STATUS_INVALID_PARAMETER;
    }
    {
        NTSTATUS wst = GclHwWaitPending(Hw);
        if (!NT_SUCCESS(wst)) return wst;
    }
    copyEx = (GCL6_LAUNCH_EX *)ExAllocatePool2(
        POOL_FLAG_NON_PAGED, sizeof(GCL6_LAUNCH_EX), 'xCpG');
    if (!copyEx) {
        return STATUS_INSUFFICIENT_RESOURCES;
    }
    nVec = vecBytes / 16ULL;
    blocks = (ULONG)((nVec + 255ULL) / 256ULL);
    if (blocks > 656U) blocks = 656U;
    if (blocks == 0U) blocks = 1U;
    n32 = (UINT32)nVec;

    copyEx->magic = GCL6_MAGIC;
    copyEx->grid[0] = blocks; copyEx->grid[1] = 1U; copyEx->grid[2] = 1U;
    copyEx->block[0] = 256U; copyEx->block[1] = 1U; copyEx->block[2] = 1U;
    copyEx->regs = GCL_COPY_U4_REGS;
    copyEx->param_bytes = 20U;
    RtlCopyMemory(copyEx->params + 0, &SrcVa, 8);
    RtlCopyMemory(copyEx->params + 8, &DstVa, 8);
    RtlCopyMemory(copyEx->params + 16, &n32, 4);

    {
        NTSTATUS st = GclLaunchCopyKernel(Hw, copyEx);
        ExFreePoolWithTag(copyEx, 'xCpG');
        Hw->DataDirty = TRUE;
        GclPublishUmState(Hw);
        return st;
    }
}

NTSTATUS GclHwCopyD2D(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONGLONG SrcVa,
    _In_ ULONGLONG DstVa,
    _In_ ULONGLONG Bytes)
{
    return GclHwCopyD2DEx(Hw, SrcVa, DstVa, Bytes, FALSE);
}

BOOLEAN GclHwArenaAlloc(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_bytes_(TextLen + C2Len) const UCHAR *Code,
    _In_ ULONG TextLen,
    _In_ ULONG C2Len,
    _Out_ ULONGLONG *OutCodeVa,
    _Out_ ULONGLONG *OutCb2Va)
{
    ULONG textAligned = (TextLen + 255U) & ~255U;
    ULONG c2Aligned = (C2Len + 255U) & ~255U;
    ULONG need = textAligned + c2Aligned;
    ULONG maxChunks = Hw->CodeArenaMaxChunks;
    *OutCodeVa = 0ULL;
    *OutCb2Va = 0ULL;
    if (maxChunks == 0U || maxChunks > GCL_CODE_ARENA_CHUNKS) {
        maxChunks = GclCodeArenaChunksForVram(Hw->VramBytes);
    }
    if (!Code || TextLen == 0 || need > (GCL_CODE_MAX_BYTES + GCL_CB2_MAX_BYTES)) return FALSE;
    if (Hw->CodeArenaVidPa && Hw->HwReady && Hw->CodeArenaBuf[0].Cpu && Hw->CodeArenaStagePt.Cpu) {
        ULONGLONG totalLimit = (ULONGLONG)maxChunks * (ULONGLONG)GCL_CODE_ARENA_CHUNK_BYTES - 4096ULL;
        ULONGLONG curOff = (ULONGLONG)Hw->CodeArenaChunk * (ULONGLONG)GCL_CODE_ARENA_CHUNK_BYTES + (ULONGLONG)Hw->CodeArenaOff;
        if (curOff + (ULONGLONG)need > totalLimit) return FALSE;
        {
            ULONGLONG dstBaseVa = GCL_CODE_ARENA_VA_BASE + curOff;
            PUCHAR dst = Hw->CodeArenaBuf[0].Cpu;
            BOOLEAN directCe2 = (Hw->Ce2Ready && !Hw->Ce2Disabled && Hw->Ce2RingBuf.Cpu != NULL && Hw->Ce2UserdPa != 0ULL);
            ULONG copied = 0U;
            if (!directCe2 && !(Hw->CeReady && !Hw->CeDisabled)) {
                NTSTATUS cst0 = GclHwEnsureCopyCode(Hw);
                if (!NT_SUCCESS(cst0)) return FALSE;
            }
            while (copied < need) {
                ULONG step = need - copied;
                NTSTATUS cst;
                if (step > GCL_CODE_ARENA_CHUNK_BYTES) step = GCL_CODE_ARENA_CHUNK_BYTES;
                RtlZeroMemory(dst, step);
                if (copied < TextLen) {
                    ULONG n = TextLen - copied;
                    if (n > step) n = step;
                    RtlCopyMemory(dst, Code + copied, n);
                }
                if (C2Len > 0U && copied + step > textAligned && copied < textAligned + C2Len) {
                    ULONG s0 = (copied > textAligned) ? copied : textAligned;
                    ULONG s1 = (copied + step < textAligned + C2Len) ? (copied + step) : (textAligned + C2Len);
                    RtlCopyMemory(dst + (s0 - copied), Code + TextLen + (s0 - textAligned), s1 - s0);
                }
                KeMemoryBarrier();
                if (directCe2) {
                    cst = GclHwCeCopyEx(Hw, GCL_CODE_ARENA_STAGE_VA, dstBaseVa + (ULONGLONG)copied, step, FALSE, FALSE, NULL);
                } else {
                    cst = GclHwCopyD2DEx(Hw, GCL_CODE_ARENA_STAGE_VA, dstBaseVa + (ULONGLONG)copied, step, TRUE);
                }
                if (!NT_SUCCESS(cst)) return FALSE;
                copied += step;
            }
            *OutCodeVa = dstBaseVa;
            if (C2Len > 0U) *OutCb2Va = dstBaseVa + (ULONGLONG)textAligned;
            curOff += (ULONGLONG)need;
            Hw->CodeArenaChunk = (ULONG)(curOff / (ULONGLONG)GCL_CODE_ARENA_CHUNK_BYTES);
            Hw->CodeArenaOff = (ULONG)(curOff % (ULONGLONG)GCL_CODE_ARENA_CHUNK_BYTES);
            Hw->DataDirty = TRUE;
            KeMemoryBarrier();
            return TRUE;
        }
    }
    if (need > GCL_CODE_ARENA_CHUNK_BYTES) return FALSE;
    while (Hw->CodeArenaChunk < maxChunks) {
        ULONG c = Hw->CodeArenaChunk;
        ULONG chunkLimit = (c + 1U == maxChunks)
            ? (GCL_CODE_ARENA_CHUNK_BYTES - 4096U) : GCL_CODE_ARENA_CHUNK_BYTES;
        if (Hw->CodeArenaOff + need <= chunkLimit) {
            ULONG off = Hw->CodeArenaOff;
            ULONGLONG baseVa = GCL_CODE_ARENA_VA_BASE + (ULONGLONG)c * GCL_CODE_ARENA_CHUNK_BYTES;
            if (!Hw->CodeArenaPts[c].Cpu || !Hw->CodeArenaBuf[c].Cpu) return FALSE;
            RtlCopyMemory(Hw->CodeArenaBuf[c].Cpu + off, Code, TextLen);
            if (textAligned > TextLen) {
                RtlZeroMemory(Hw->CodeArenaBuf[c].Cpu + off + TextLen, textAligned - TextLen);
            }
            *OutCodeVa = baseVa + off;
            if (C2Len > 0) {
                RtlCopyMemory(Hw->CodeArenaBuf[c].Cpu + off + textAligned, Code + TextLen, C2Len);
                if (c2Aligned > C2Len) {
                    RtlZeroMemory(Hw->CodeArenaBuf[c].Cpu + off + textAligned + C2Len, c2Aligned - C2Len);
                }
                *OutCb2Va = baseVa + off + textAligned;
            }
            Hw->CodeArenaOff = off + need;
            Hw->DataDirty = TRUE;
            KeMemoryBarrier();
            GclPublishUmState(Hw);
            return TRUE;
        }
        Hw->CodeArenaChunk++;
        Hw->CodeArenaOff = 0U;
    }
    return FALSE;
}

static NTSTATUS GclWaitTagLocked(_Inout_ GCL_HW_CTX *Hw, _In_ u32 WaitTag)
{
    volatile u32 *sem;
    u64 qpcFreq = Hw->QpcFreq ? (u64)Hw->QpcFreq : 10000000ULL;
    u64 deadline = 0ULL;
    u32 spins = 0U;

    if (!WaitTag) return STATUS_SUCCESS;
    sem = (volatile u32 *)Hw->KernelSemBuf.Cpu;
    if (!sem) return STATUS_SUCCESS;
    while ((INT32)(*sem - WaitTag) < 0) {
        if ((++spins & 511U) == 0U) {
            u64 now = (u64)KeQueryPerformanceCounter(NULL).QuadPart;
            if (!deadline) deadline = now + (qpcFreq * 3ULL);
            else if (now >= deadline) {
                GclCaptureHangDiag(Hw, WaitTag, *sem);
                Hw->SeqDiag[0] = MmioR32(Hw, 0x400108U);
                Hw->SeqDiag[1] = MmioR32(Hw, 0x400700U);
                Hw->SeqDiag[2] = MmioR32(Hw, 0x400704U);
                Hw->SeqDiag[3] = MmioR32(Hw, 0x400708U);
                Hw->PendingTag = 0U;
                Hw->BankTag[0] = 0U;
                Hw->BankTag[1] = 0U;
                Hw->NextBank = 0U;
                RtlZeroMemory(Hw->GraphRingTag, sizeof(Hw->GraphRingTag));
                Hw->GraphRingNext = 0U;
                {
                    ULONG gi;
                    for (gi = 0U; gi < GCL_MAX_GRAPHS; gi++) Hw->Graphs[gi].LastTag = 0U;
                }
                Hw->PendingRc = -110;
                Hw->PushInit = FALSE;
                Hw->Qmd0Init = FALSE;
                Hw->ChannelStateInit = FALSE; Hw->LastReleaseWfi = FALSE;
                Hw->LastGraphHandle = 0U;
                Hw->LastWindow = 0xFFFFFFFFU;
                Hw->TlbDirty = TRUE;
                GclPublishUmState(Hw);
                return STATUS_IO_TIMEOUT;
            }
            YieldProcessor();
        }
    }
    Hw->PendingSemVal = *sem;
    Hw->PendingRc = 0;
    return STATUS_SUCCESS;
}

static NTSTATUS GclWaitPendingLocked(_Inout_ GCL_HW_CTX *Hw)
{
    NTSTATUS st = STATUS_SUCCESS;
    if (Hw->Ce2PendingTag) {
        st = GclWaitCe2TagLocked(Hw, Hw->Ce2PendingTag);
        if (!NT_SUCCESS(st)) return st;
        Hw->Ce2SyncedOnGrTag = Hw->Ce2PendingTag;
        Hw->Ce2PendingTag = 0U;
    }
    if (!Hw->PendingTag) return STATUS_SUCCESS;
    st = GclWaitTagLocked(Hw, Hw->PendingTag);
    if (NT_SUCCESS(st)) {
        Hw->PendingTag = 0U;
        Hw->BankTag[0] = 0U;
        Hw->BankTag[1] = 0U;
    }
    return st;
}

NTSTATUS GclHwWaitPending(_Inout_ GCL_HW_CTX *Hw)
{
    NTSTATUS st;
    BOOLEAN umDirty = (Hw->KernelSemBuf.Cpu && ((volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x100))[2] == 1U);
    if (!Hw->PendingTag && !Hw->Ce2PendingTag && !umDirty) return STATUS_SUCCESS;
    ExAcquireFastMutex(&Hw->SubmitLock);
    GclSyncFromUmState(Hw);
    st = GclWaitPendingLocked(Hw);
    GclPublishUmState(Hw);
    ExReleaseFastMutex(&Hw->SubmitLock);
    return st;
}

BOOLEAN GclHwIsPending(_Inout_ GCL_HW_CTX *Hw)
{
    u32 waitTag;
    BOOLEAN locked = FALSE;
    BOOLEAN res = FALSE;
    if (!Hw || !Hw->HwReady) return FALSE;
    if (KeGetCurrentIrql() <= APC_LEVEL) {
        ExAcquireFastMutex(&Hw->SubmitLock);
        locked = TRUE;
    }
    waitTag = Hw->PendingTag;
    if (Hw->KernelSemBuf.Cpu) {
        volatile u32 *umState = (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x100);
        if (umState[2] == 1U && umState[8]) waitTag = umState[8];
    }
    if (Hw->Ce2PendingTag && Hw->KernelSemBuf.Cpu) {
        volatile u32 *ce2Sem = (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380);
        if ((INT32)(*ce2Sem - Hw->Ce2PendingTag) < 0) { res = TRUE; goto out; }
        Hw->Ce2SyncedOnGrTag = Hw->Ce2PendingTag;
        Hw->Ce2PendingTag = 0U;
    }
    if (!waitTag) { res = FALSE; goto out; }
    if (!Hw->KernelSemBuf.Cpu) {
        Hw->PendingTag = 0U;
        res = FALSE;
        goto out;
    }
    if ((INT32)(*(volatile u32 *)Hw->KernelSemBuf.Cpu - waitTag) >= 0) {
        Hw->PendingSemVal = *(volatile u32 *)Hw->KernelSemBuf.Cpu;
        Hw->PendingTag = 0U;
        Hw->BankTag[0] = 0U;
        Hw->BankTag[1] = 0U;
        Hw->PendingRc = 0;
        res = FALSE;
        goto out;
    }
    res = TRUE;
out:
    if (locked) ExReleaseFastMutex(&Hw->SubmitLock);
    return res;
}

VOID GclHwGraphsReset(_Inout_ GCL_HW_CTX *Hw)
{
    ULONG i;
    if (!NT_SUCCESS(GclHwWaitPending(Hw))) return;
    for (i = 0; i < GCL_MAX_GRAPHS; i++) {
        if (Hw->Graphs[i].PushCpu) { ExFreePoolWithTag(Hw->Graphs[i].PushCpu, 'g6DP'); Hw->Graphs[i].PushCpu = NULL; }
    }
    RtlZeroMemory(Hw->Graphs, sizeof(Hw->Graphs));
    Hw->GraphArenaHint = Hw->GraphArenaUsed = 0U;
    RtlZeroMemory(Hw->GraphArenaBits, sizeof(Hw->GraphArenaBits));
    Hw->LastGraphHandle = 0U;
}

/* Per-device sequential queue. Graph entries are 256-byte aligned.
 * Only commit after successful upload, so a failed relocation keeps the
 * previous allocation live and a failed build consumes no arena space. */
static BOOLEAN GclGraphFindSpace(GCL_HW_CTX *Hw, ULONG bytes, ULONG *off)
{
    return gcl_rs_graph_find_space(
        Hw->GraphArenaBits,
        (u32)(sizeof(Hw->GraphArenaBits) / sizeof(Hw->GraphArenaBits[0])),
        Hw->GraphArenaBytes,
        Hw->GraphArenaUsed,
        Hw->GraphArenaHint,
        bytes,
        off) != 0U;
}

static VOID GclGraphCommitSpace(GCL_HW_CTX *Hw, ULONG off, ULONG bytes)
{
    gcl_rs_graph_commit_space(
        Hw->GraphArenaBits,
        (u32)(sizeof(Hw->GraphArenaBits) / sizeof(Hw->GraphArenaBits[0])),
        Hw->GraphArenaBytes,
        &Hw->GraphArenaUsed,
        &Hw->GraphArenaHint,
        off,
        bytes);
}

static VOID GclGraphFreeSpace(GCL_HW_CTX *Hw, ULONG off, ULONG bytes)
{
    gcl_rs_graph_free_space(
        Hw->GraphArenaBits,
        (u32)(sizeof(Hw->GraphArenaBits) / sizeof(Hw->GraphArenaBits[0])),
        &Hw->GraphArenaUsed,
        &Hw->GraphArenaHint,
        off,
        bytes);
}

NTSTATUS GclHwGraphBuild(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_(Count) const GCL6_LAUNCH_EX *Items,
    _In_reads_(Count) const GCL_BATCH_META *Metas,
    _In_ ULONG Count,
    _Out_ ULONG *OutHandle)
{
    ULONG *pendingPush = NULL;
    ULONG slot = GCL_MAX_GRAPHS;
    ULONG i, s;
    ULONG curOff;
    ULONG totalBytes = 0U;
    ULONG *nodeCbOff = NULL;
    ULONG *nodeCbSize = NULL;
    ULONG *nodeQmdOff = NULL;
    u64 *rep3Arr = NULL;
    u64 vaSem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG;
    u64 vaTailQmd = GCL_CTRL_VA_BASE + 144ULL * GCL_PG;
    u64 baseVa;
    PUCHAR stage = Hw->CodeArenaBuf[0].Cpu;
    ULONG chunkStartOff = 0U;
    ULONG chunkUsed = 0U;
    BOOLEAN isDag = FALSE;
    ULONG pushOff = 0U;
    ULONG dagSemOff = 0U;
    ULONG pushWords = 0U;
    ULONG pushBytes = 0U;
    ULONG usedSemMask = 0U;
    ULONG numUsedSems = 0U;
    BOOLEAN emitDagState = FALSE;
    u64 dagSemBase = 0ULL;
    NTSTATUS status = STATUS_SUCCESS;

    *OutHandle = 0U;
    RtlZeroMemory(Hw->GraphBuildDiag, sizeof(Hw->GraphBuildDiag));
    Hw->GraphBuildDiag[1] = GclHwQueryFreeVram(Hw);
    Hw->GraphBuildDiag[2] = (ULONGLONG)Hw->GraphArenaUsed;
    if (!Hw->HwReady || !Hw->GraphArenaVidPa || !Hw->GraphArenaBytes || !stage || !Hw->CodeArenaStagePt.Cpu) {
        Hw->GraphBuildDiag[3] = 10ULL;
        return STATUS_NOT_SUPPORTED;
    }
    if (!(Hw->CeReady && !Hw->CeDisabled) && !NT_SUCCESS(GclHwEnsureCopyCode(Hw))) {
        Hw->GraphBuildDiag[3] = 11ULL;
        return STATUS_NOT_SUPPORTED;
    }
    status = GclHwWaitPending(Hw);
    if (!NT_SUCCESS(status)) { Hw->GraphBuildDiag[3] = 12ULL; return status; }
    Hw->LastGraphHandle = 0U;
    if (!Items || !Metas || Count < 2U || Count > 2048U) {
        Hw->GraphBuildDiag[3] = 13ULL;
        return STATUS_INVALID_PARAMETER;
    }
    {
        ULONG maxLmem = 0U;
        for (s = 0; s < Count; s++) {
            if (Items[s].lmem_bytes > maxLmem) maxLmem = Items[s].lmem_bytes;
        }
        Hw->GraphBuildDiag[0] = (ULONGLONG)maxLmem;
        if (maxLmem > 0U) {
            status = GclHwEnsureLocalMem(Hw, maxLmem);
            if (!NT_SUCCESS(status)) { Hw->GraphBuildDiag[3] = 1ULL; return status; }
        }
    }
    for (i = 0; i < GCL_MAX_GRAPHS; i++) {
        if (!Hw->Graphs[i].Valid) { slot = i; break; }
    }
    if (slot == GCL_MAX_GRAPHS) { Hw->GraphBuildDiag[3] = 2ULL; return STATUS_INSUFFICIENT_RESOURCES; }

    rep3Arr = (u64 *)ExAllocatePool2(POOL_FLAG_NON_PAGED, (SIZE_T)Count * (sizeof(u64) + 4U * sizeof(ULONG)), 'g6LG');
    if (!rep3Arr) { Hw->GraphBuildDiag[3] = 3ULL; return STATUS_INSUFFICIENT_RESOURCES; }
    nodeCbOff = (ULONG *)(rep3Arr + Count);
    nodeCbSize = nodeCbOff + Count;
    nodeQmdOff = nodeCbSize + Count;
    {
        ULONG *paramBytesArr = nodeQmdOff + Count;
        for (s = 0; s < Count; s++) {
            rep3Arr[s] = Items[s].rep[3];
            paramBytesArr[s] = Items[s].param_bytes;
        }
        isDag = (Count >= 2U && (Items[0].rep[3] & GCL6_DAG_FLAG_VALID) != 0ULL) ? TRUE : FALSE;
        if (!gcl_rs_graph_layout_nodes(paramBytesArr, Count, nodeCbOff, nodeCbSize, nodeQmdOff, &totalBytes)) {
            status = STATUS_INVALID_PARAMETER;
            goto out;
        }
    }
    if (isDag) {
        emitDagState = (!Hw->ChannelStateInit ||
                        Hw->ChannelStateLmemVa != Hw->LocalMemVa ||
                        Hw->ChannelStateLmemTpc != Hw->LocalMemPerTpc ||
                        Hw->ChannelStateTexGen != Hw->TexPoolGen) ? TRUE : FALSE;
        if (!gcl_rs_dag_scan_header(rep3Arr, Count, emitDagState ? 1U : 0U,
                Hw->LocalMemVa != 0ULL ? 1U : 0U, Hw->TexPoolBuf.Pa != 0ULL ? 1U : 0U,
                Hw->TexPoolGen, GCL_CODE_ARENA_CHUNK_BYTES,
                &usedSemMask, &pushWords, &pushBytes)) {
            isDag = FALSE;
            pushWords = 0U;
            pushBytes = 0U;
        } else {
            pushOff = totalBytes;
            totalBytes += pushBytes;
            dagSemOff = totalBytes;
            totalBytes += 256U;
        }
        (void)numUsedSems;
    }
    if (!GclGraphFindSpace(Hw, totalBytes, &curOff)) {
        Hw->GraphBuildDiag[2] = (ULONGLONG)Hw->GraphArenaUsed;
        Hw->GraphBuildDiag[3] = 4ULL;
        status = STATUS_INSUFFICIENT_RESOURCES;
        goto out;
    }

    baseVa = GCL_GRAPH_ARENA_VA_BASE + (ULONGLONG)curOff;
    /* Place DAG semaphores in per-graph VRAM (L2-local, zero PCIe traffic) */
    dagSemBase = isDag ? (baseVa + (ULONGLONG)dagSemOff) : 0ULL;
    chunkStartOff = 0U;
    chunkUsed = 0U;

    ULONG waveIdx = 0U;
    for (s = 0; s < Count; s++) {
        const GCL6_LAUNCH_EX *l = &Items[s];
        const GCL_BATCH_META *m = &Metas[s];
        ULONG cbSz = nodeCbSize[s];
        ULONG need = cbSz + 256U;
        u32 *cb;
        u32 *qmd;
        u64 vaCb = baseVa + (ULONGLONG)nodeCbOff[s];
        u64 sCodeVa = m->CodeVa;
        GCL_RS_GRAPH_NODE_INPUT nodeIn;
        GCL_RS_QMD_SPEC spec;

        if (!sCodeVa) { Hw->GraphBuildDiag[3] = 14ULL; status = STATUS_INVALID_PARAMETER; goto out; }
        if (chunkUsed + need > GCL_CODE_ARENA_CHUNK_BYTES) {
            KeMemoryBarrier();
            status = GclHwCopyD2DEx(Hw, GCL_CODE_ARENA_STAGE_VA, baseVa + (ULONGLONG)chunkStartOff, chunkUsed, TRUE);
            if (!NT_SUCCESS(status)) { Hw->GraphBuildDiag[3] = 5ULL; goto out; }
            chunkStartOff += chunkUsed;
            chunkUsed = 0U;
        }

        cb = (u32 *)(stage + chunkUsed);
        gcl_rs_cb0_fill_header(cb, cbSz / 4U, l->block, l->grid, vaCb);
        if (l->param_bytes && l->param_bytes <= sizeof(l->params)) {
            RtlCopyMemory((PUCHAR)cb + 0x160, l->params, l->param_bytes);
        }
        chunkUsed += cbSz;

        qmd = (u32 *)(stage + chunkUsed);
        chunkUsed += 256U;
        RtlZeroMemory(&nodeIn, sizeof(nodeIn));
        nodeIn.block[0] = l->block[0]; nodeIn.block[1] = l->block[1]; nodeIn.block[2] = l->block[2];
        nodeIn.grid[0] = l->grid[0]; nodeIn.grid[1] = l->grid[1]; nodeIn.grid[2] = l->grid[2];
        nodeIn.shared_bytes = l->shared_bytes;
        nodeIn.regs_packed = l->regs;
        nodeIn.lmem_bytes = l->lmem_bytes;
        nodeIn.boot0 = Hw->Boot0;
        nodeIn.cb0_va = vaCb;
        nodeIn.cb0_size = cbSz;
        nodeIn.node_idx = s;
        nodeIn.code_va = sCodeVa;
        nodeIn.code_bytes = m->CodeBytes;
        nodeIn.is_dag = isDag ? 1U : 0U;
        nodeIn.first_rep2 = Items[0].rep[2];
        nodeIn.rep3 = l->rep[3];
        nodeIn.base_va = baseVa;
        nodeIn.dag_sem_base = dagSemBase;
        nodeIn.wave_idx = waveIdx;
        nodeIn.cb2_va = m->Cb2Va;
        nodeIn.cb2_bytes = m->Cb2Bytes;
        nodeIn.cb3_va = m->Cb3Va;
        nodeIn.cb3_bytes = m->Cb3Bytes;
        nodeIn.fallback_cb3_va = GCL_CB3_EXT_VA;
        nodeIn.fallback_cb3_bytes = Hw->Cb3Bytes;
        nodeIn.cb4_va = m->Cb4Va;
        nodeIn.cb4_bytes = m->Cb4Bytes;
        nodeIn.fallback_cb4_va = GCL_CB4_EXT_VA;
        nodeIn.fallback_cb4_bytes = Hw->Cb4Bytes;
        if (!gcl_rs_graph_build_node_spec(&nodeIn, nodeQmdOff, Count, &spec)) {
            status = STATUS_INVALID_PARAMETER;
            goto out;
        }
        gcl_rs_qmd_build_node(qmd, 64U, &spec);
        if (isDag && (l->rep[3] & GCL6_DAG_FLAG_WAVE_JOIN)) waveIdx++;
    }

    if (isDag && pushBytes > 0U) {
        u32 *pb;
        ULONG nw = 0U;
        if (chunkUsed + pushBytes + 256U > GCL_CODE_ARENA_CHUNK_BYTES) {
            KeMemoryBarrier();
            status = GclHwCopyD2DEx(Hw, GCL_CODE_ARENA_STAGE_VA, baseVa + (ULONGLONG)chunkStartOff, chunkUsed, TRUE);
            if (!NT_SUCCESS(status)) goto out;
            chunkStartOff += chunkUsed;
            chunkUsed = 0U;
        }
        pb = (u32 *)(stage + chunkUsed);
        RtlZeroMemory(pb, pushBytes + 256U);
        Hw->Graphs[slot].LmemPatchOff = 0U;
        nw = gcl_rs_dag_emit_pushbuf(
            pb, pushBytes / sizeof(u32), rep3Arr, nodeQmdOff, Count,
            baseVa, dagSemBase, usedSemMask, emitDagState ? 1U : 0U,
            Hw->ComputeClass, Hw->LocalMemVa, Hw->LocalMemPerTpc,
            Hw->TexPoolBuf.Pa != 0ULL ? 1U : 0U, Hw->TexPoolGen,
            GCL_TSC_VA, GCL_TIC_VA, &Hw->Graphs[slot].LmemPatchOff);
        pushWords = nw;
        if (nw > 0U) {
            if (nw > 30U * 1024U || nw > pushBytes / sizeof(ULONG)) {
                status = STATUS_INVALID_PARAMETER;
                goto out;
            }
            pendingPush = (ULONG *)ExAllocatePool2(POOL_FLAG_NON_PAGED, (SIZE_T)nw * sizeof(ULONG), 'g6DP');
            if (!pendingPush) { status = STATUS_INSUFFICIENT_RESOURCES; goto out; }
            RtlCopyMemory(pendingPush, pb, (SIZE_T)nw * sizeof(ULONG));
        }
        chunkUsed += pushBytes + 256U;
    }

    if (chunkUsed > 0U) {
        KeMemoryBarrier();
        status = GclHwCopyD2DEx(Hw, GCL_CODE_ARENA_STAGE_VA, baseVa + (ULONGLONG)chunkStartOff, chunkUsed, TRUE);
        if (!NT_SUCCESS(status)) goto out;
    }

    Hw->Graphs[slot].PushCpu = pendingPush;
    pendingPush = NULL;
    Hw->Graphs[slot].Valid = TRUE;
    Hw->Graphs[slot].IsDag = isDag;
    Hw->Graphs[slot].Count = Count;
    Hw->Graphs[slot].ArenaOff = curOff;
    Hw->Graphs[slot].ArenaBytes = totalBytes;
    Hw->Graphs[slot].StartQmdVa = baseVa + (ULONGLONG)nodeQmdOff[0];
    Hw->Graphs[slot].PushVa = isDag ? (baseVa + (ULONGLONG)pushOff) : 0ULL;
    Hw->Graphs[slot].DagSemVa = dagSemBase;
    Hw->Graphs[slot].PushWords = isDag ? pushWords : 0U;
    Hw->Graphs[slot].BuiltLocalMemVa = Hw->LocalMemVa;
    Hw->Graphs[slot].BuiltLocalMemPerTpc = Hw->LocalMemPerTpc;
    Hw->Graphs[slot].BuiltTexGen = Hw->TexPoolGen;
    Hw->Graphs[slot].LastTag = 0U;
    (void)vaSem; (void)vaTailQmd;
    GclGraphCommitSpace(Hw, curOff, totalBytes);
    Hw->DataDirty = TRUE;
    GclPublishUmState(Hw);
    *OutHandle = slot + 1U;
out:
    if (pendingPush) ExFreePoolWithTag(pendingPush, 'g6DP');
    if (rep3Arr) ExFreePoolWithTag(rep3Arr, 'g6LG');
    return status;
}

NTSTATUS GclHwGraphUpdate(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONG Handle,
    _In_reads_(Count) const GCL6_LAUNCH_EX *Items,
    _In_reads_(Count) const GCL_BATCH_META *Metas,
    _In_ ULONG Count)
{
    GCL_PREBUILT_GRAPH *g;
    u32 pendingTail[64];
    ULONG slot, i, s, curOff, totalBytes = 0U;
    ULONG *nodeCbOff = NULL, *nodeCbSize = NULL, *nodeQmdOff = NULL;
    u64 vaSem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG;
    u64 vaTailQmd = GCL_CTRL_VA_BASE + 144ULL * GCL_PG;
    u64 baseVa;
    PUCHAR stage = Hw->CodeArenaBuf[0].Cpu;
    ULONG chunkStartOff = 0U, chunkUsed = 0U;
    NTSTATUS status = STATUS_SUCCESS;

    if (!Hw->HwReady || !Hw->GraphArenaVidPa || !Hw->GraphArenaBytes || !stage || !Hw->CodeArenaStagePt.Cpu) {
        return STATUS_NOT_SUPPORTED;
    }
    if (!Items || !Metas || Count < 2U || Count > 2048U || Handle == 0U || Handle > GCL_MAX_GRAPHS) {
        return STATUS_INVALID_PARAMETER;
    }
    slot = Handle - 1U;
    g = &Hw->Graphs[slot];
    if (!g->Valid) return STATUS_INVALID_PARAMETER;
    if (g->IsDag) return STATUS_NOT_SUPPORTED;
    if (!(Hw->CeReady && !Hw->CeDisabled) && !NT_SUCCESS(GclHwEnsureCopyCode(Hw))) return STATUS_NOT_SUPPORTED;
    status = GclHwWaitPending(Hw);
    if (!NT_SUCCESS(status)) return status;
    Hw->LastGraphHandle = 0U;
    {
        ULONG maxLmem = 0U;
        for (s = 0; s < Count; s++) {
            if (Items[s].lmem_bytes > maxLmem) maxLmem = Items[s].lmem_bytes;
        }
        if (maxLmem > 0U) {
            status = GclHwEnsureLocalMem(Hw, maxLmem);
            if (!NT_SUCCESS(status)) return status;
        }
    }

    nodeCbOff = (ULONG *)ExAllocatePool2(POOL_FLAG_NON_PAGED, (SIZE_T)Count * 4U * sizeof(ULONG), 'g6GU');
    if (!nodeCbOff) return STATUS_INSUFFICIENT_RESOURCES;
    nodeCbSize = nodeCbOff + Count;
    nodeQmdOff = nodeCbSize + Count;
    {
        ULONG *paramBytesArr = nodeQmdOff + Count;
        for (s = 0; s < Count; s++) {
            paramBytesArr[s] = Items[s].param_bytes;
        }
        if (!gcl_rs_graph_layout_nodes(paramBytesArr, Count, nodeCbOff, nodeCbSize, nodeQmdOff, &totalBytes)) {
            status = STATUS_INVALID_PARAMETER;
            goto out;
        }
    }

    if (totalBytes <= g->ArenaBytes) {
        curOff = g->ArenaOff; /* Rewrite IN-PLACE: zero arena leak! */
    } else if (!GclGraphFindSpace(Hw, totalBytes, &curOff)) {
        status = STATUS_INSUFFICIENT_RESOURCES;
        goto out;
    }

    baseVa = GCL_GRAPH_ARENA_VA_BASE + (ULONGLONG)curOff;
    ULONG waveIdx = 0U;
    for (s = 0; s < Count; s++) {
        const GCL6_LAUNCH_EX *l = &Items[s];
        const GCL_BATCH_META *m = &Metas[s];
        ULONG cbSz = nodeCbSize[s];
        ULONG need = cbSz + 256U;
        u32 *cb, *qmd;
        u64 vaCb = baseVa + (ULONGLONG)nodeCbOff[s];
        u64 sCodeVa = m->CodeVa;
        GCL_RS_GRAPH_NODE_INPUT nodeIn;
        GCL_RS_QMD_SPEC spec;
        if (!sCodeVa) { status = STATUS_INVALID_PARAMETER; goto out; }
        if (chunkUsed + need > GCL_CODE_ARENA_CHUNK_BYTES) {
            KeMemoryBarrier();
            status = GclHwCopyD2DEx(Hw, GCL_CODE_ARENA_STAGE_VA, baseVa + (ULONGLONG)chunkStartOff, chunkUsed, TRUE);
            if (!NT_SUCCESS(status)) goto out;
            chunkStartOff += chunkUsed;
            chunkUsed = 0U;
        }

        cb = (u32 *)(stage + chunkUsed);
        gcl_rs_cb0_fill_header(cb, cbSz / 4U, l->block, l->grid, vaCb);
        if (l->param_bytes && l->param_bytes <= sizeof(l->params)) {
            RtlCopyMemory((PUCHAR)cb + 0x160, l->params, l->param_bytes);
        }
        chunkUsed += cbSz;

        qmd = (u32 *)(stage + chunkUsed);
        chunkUsed += 256U;
        RtlZeroMemory(&nodeIn, sizeof(nodeIn));
        nodeIn.block[0] = l->block[0]; nodeIn.block[1] = l->block[1]; nodeIn.block[2] = l->block[2];
        nodeIn.grid[0] = l->grid[0]; nodeIn.grid[1] = l->grid[1]; nodeIn.grid[2] = l->grid[2];
        nodeIn.shared_bytes = l->shared_bytes;
        nodeIn.regs_packed = l->regs;
        nodeIn.lmem_bytes = l->lmem_bytes;
        nodeIn.boot0 = Hw->Boot0;
        nodeIn.cb0_va = vaCb;
        nodeIn.cb0_size = cbSz;
        nodeIn.node_idx = s;
        nodeIn.code_va = sCodeVa;
        nodeIn.code_bytes = m->CodeBytes;
        nodeIn.is_dag = g->IsDag ? 1U : 0U;
        nodeIn.first_rep2 = Items[0].rep[2];
        nodeIn.rep3 = l->rep[3];
        nodeIn.base_va = baseVa;
        nodeIn.dag_sem_base = g->DagSemVa;
        nodeIn.wave_idx = waveIdx;
        nodeIn.cb2_va = m->Cb2Va;
        nodeIn.cb2_bytes = m->Cb2Bytes;
        nodeIn.cb3_va = m->Cb3Va;
        nodeIn.cb3_bytes = m->Cb3Bytes;
        nodeIn.fallback_cb3_va = GCL_CB3_EXT_VA;
        nodeIn.fallback_cb3_bytes = Hw->Cb3Bytes;
        nodeIn.cb4_va = m->Cb4Va;
        nodeIn.cb4_bytes = m->Cb4Bytes;
        nodeIn.fallback_cb4_va = GCL_CB4_EXT_VA;
        nodeIn.fallback_cb4_bytes = Hw->Cb4Bytes;
        if (!gcl_rs_graph_build_node_spec(&nodeIn, nodeQmdOff, Count, &spec)) {
            status = STATUS_INVALID_PARAMETER;
            goto out;
        }
        gcl_rs_qmd_build_node(qmd, 64U, &spec);
        if (g->IsDag && (l->rep[3] & GCL6_DAG_FLAG_WAVE_JOIN)) waveIdx++;
    }
    if (chunkUsed > 0U) {
        KeMemoryBarrier();
        status = GclHwCopyD2DEx(Hw, GCL_CODE_ARENA_STAGE_VA, baseVa + (ULONGLONG)chunkStartOff, chunkUsed, TRUE);
        if (!NT_SUCCESS(status)) goto out;
    }
    (void)pendingTail; (void)vaSem; (void)vaTailQmd;
    g->Count = Count;
    if (curOff != g->ArenaOff) {
        GclGraphCommitSpace(Hw, curOff, totalBytes);
        GclGraphFreeSpace(Hw, g->ArenaOff, g->ArenaBytes);
        g->ArenaOff = curOff;
    } else if (totalBytes < g->ArenaBytes) {
        GclGraphFreeSpace(Hw, curOff + totalBytes, g->ArenaBytes - totalBytes);
    }
    g->ArenaBytes = totalBytes;
    g->StartQmdVa = baseVa + (ULONGLONG)nodeQmdOff[0];
    Hw->DataDirty = TRUE;
    GclPublishUmState(Hw);
    (void)i;
out:
    if (nodeCbOff) ExFreePoolWithTag(nodeCbOff, 'g6GU');
    return status;
}

NTSTATUS GclHwGraphDestroy(_Inout_ GCL_HW_CTX *Hw, _In_ ULONG Handle)
{
    GCL_PREBUILT_GRAPH *g;
    NTSTATUS st;
    if (Handle == 0U || Handle > GCL_MAX_GRAPHS) return STATUS_INVALID_PARAMETER;
    g = &Hw->Graphs[Handle - 1U];
    if (!g->Valid) return STATUS_INVALID_PARAMETER;
    st = GclHwWaitPending(Hw);
    if (!NT_SUCCESS(st)) return st;
    GclGraphFreeSpace(Hw, g->ArenaOff, g->ArenaBytes);
    if (Hw->Graphs[Handle - 1U].PushCpu) { ExFreePoolWithTag(Hw->Graphs[Handle - 1U].PushCpu, 'g6DP'); Hw->Graphs[Handle - 1U].PushCpu = NULL; }
    Hw->Graphs[Handle - 1U].Valid = FALSE;
    Hw->Graphs[Handle - 1U].LastTag = 0U;
    if (Hw->LastGraphHandle == Handle) Hw->LastGraphHandle = 0U;
    return STATUS_SUCCESS;
}

NTSTATUS GclHwGraphExec(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONG Handle)
{
    GCL_PREBUILT_GRAPH *g;
    volatile u32 *sem = (volatile u32 *)Hw->KernelSemBuf.Cpu;
    u64 *ring = (u64 *)(Hw->ImageBuf.Cpu + 5U * GCL_PG);
    u64 paUserd = Hw->ApAddr[1];
    u32 selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
    u32 offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
    u32 nextPut;
    u32 tag;
    u64 vaSem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG;
    u64 qpcFreq = Hw->QpcFreq ? (u64)Hw->QpcFreq : 10000000ULL;
    u64 deadline = 0ULL;
    u32 spins = 0U;
    BOOLEAN useVramPush;
    BOOLEAN isPipelined;
    ULONG rslot;
    u32 *gslot;
    u64 vaSlot;

    if (!Hw->HwReady || Handle == 0U || Handle > GCL_MAX_GRAPHS) return STATUS_INVALID_PARAMETER;
    g = &Hw->Graphs[Handle - 1U];
    if (!g->Valid || !g->StartQmdVa) return STATUS_INVALID_PARAMETER;

    ExAcquireFastMutex(&Hw->SubmitLock);
    GclSyncFromUmState(Hw);

    useVramPush = (g->IsDag && g->PushVa && g->PushWords > 0U &&
        g->BuiltTexGen == Hw->TexPoolGen &&
        (g->LmemPatchOff == 0U ||
         (g->BuiltLocalMemVa == Hw->LocalMemVa && g->BuiltLocalMemPerTpc == Hw->LocalMemPerTpc))) ? TRUE : FALSE;
    isPipelined = (!g->IsDag || useVramPush) ? TRUE : FALSE;
    rslot = Hw->GraphRingNext & 15U;

    if (!isPipelined) {
        ULONG bk;
        for (bk = 0U; bk < 2U; bk++) {
            if (Hw->BankTag[bk]) {
                NTSTATUS wst = GclWaitTagLocked(Hw, Hw->BankTag[bk]);
                if (!NT_SUCCESS(wst)) {
                    ExReleaseFastMutex(&Hw->SubmitLock);
                    return wst;
                }
                Hw->BankTag[bk] = 0U;
            }
        }
        if (Hw->PendingTag) {
            NTSTATUS wst = GclWaitTagLocked(Hw, Hw->PendingTag);
            if (!NT_SUCCESS(wst)) {
                ExReleaseFastMutex(&Hw->SubmitLock);
                return wst;
            }
            Hw->PendingTag = 0U;
        }
    } else {
        if (g->LastTag != 0U && (INT32)(*sem - g->LastTag) < 0) {
            NTSTATUS wst = GclWaitTagLocked(Hw, g->LastTag);
            if (!NT_SUCCESS(wst)) {
                ExReleaseFastMutex(&Hw->SubmitLock);
                return wst;
            }
        }
        if (Hw->GraphRingTag[rslot] != 0U && (INT32)(*sem - Hw->GraphRingTag[rslot]) < 0) {
            NTSTATUS wst = GclWaitTagLocked(Hw, Hw->GraphRingTag[rslot]);
            if (!NT_SUCCESS(wst)) {
                ExReleaseFastMutex(&Hw->SubmitLock);
                return wst;
            }
        }
    }

    Hw->GraphRingNext = (rslot + 1U) & 15U;
    u32 prevTag = Hw->PendingTag;
    tag = ++Hw->NextTag;
    if (!tag) tag = ++Hw->NextTag;
    nextPut = Hw->Put;
    BOOLEAN needPrevWait = (isPipelined && !Hw->LastReleaseWfi && prevTag != 0U && tag != 1U && (INT32)(*sem - prevTag) < 0) ? TRUE : FALSE;

    gslot = (u32 *)(Hw->KernelPushBuf.Cpu + (SIZE_T)GCL_GRAPH_RING_PAGE * GCL_PG + (SIZE_T)rslot * 256U);
    vaSlot = GCL_CTRL_VA_BASE + (208ULL + (u64)GCL_GRAPH_RING_PAGE) * GCL_PG + (u64)rslot * 256ULL;

    if (!g->IsDag) {
        ULONG preNw = 0U;
        if (needPrevWait) {
            preNw += gcl_rs_pb_emit_sem_execute(gslot + preNw, 6U, vaSem, prevTag, 0x00000003U);
        }
        ULONG gnw = preNw + GclEmitComputePush(Hw, gslot + preNw, g->StartQmdVa);
        gnw += gcl_rs_pb_emit_sem_execute(gslot + gnw, 6U, vaSem, tag, 0x00100001U);
        ring[nextPut] = vaSlot | ((u64)gnw << 42);
        nextPut = (nextPut + 1U) % 512U;
    } else {
        if (!useVramPush && Hw->LastGraphHandle != Handle && g->PushCpu && g->PushWords > 0U && g->PushWords <= (30U * 1024U)) {
            u32 *dstPb = (u32 *)(Hw->KernelPushBuf.Cpu + 34U * GCL_PG);
            RtlCopyMemory(dstPb, g->PushCpu, (SIZE_T)g->PushWords * sizeof(ULONG));
            if (g->LmemPatchOff != 0U && (g->LmemPatchOff + 7U) <= g->PushWords) {
                if (Hw->LocalMemVa == 0ULL) {
                    ExReleaseFastMutex(&Hw->SubmitLock);
                    return STATUS_INSUFFICIENT_RESOURCES;
                }
                gcl_rs_pb_patch_dag_lmem(dstPb, g->PushWords, g->LmemPatchOff, Hw->LocalMemVa, Hw->LocalMemPerTpc);
            }
            Hw->LastGraphHandle = Handle;
        }
        if (Hw->KernelSemBuf.Cpu && g->DagSemVa == (GCL_CTRL_VA_BASE + 12ULL * GCL_PG + 0x200ULL)) {
            RtlZeroMemory(Hw->KernelSemBuf.Cpu + 0x200, 256);
        }
        if (needPrevWait) {
            gcl_rs_pb_emit_sem_execute(gslot + 16, 6U, vaSem, prevTag, 0x00000003U);
            ring[nextPut] = (vaSlot + 64ULL) | (6ULL << 42);
            nextPut = (nextPut + 1U) % 512U;
        }
        if (Hw->Ce2Ready && Hw->Ce2PendingTag != 0U && (INT32)(Hw->Ce2PendingTag - Hw->Ce2SyncedOnGrTag) > 0 && Hw->KernelSemBuf.Cpu) {
            volatile u32 *ce2Sem = (volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380);
            if ((INT32)(*ce2Sem - Hw->Ce2PendingTag) >= 0) {
                Hw->Ce2SyncedOnGrTag = Hw->Ce2PendingTag;
                Hw->Ce2PendingTag = 0U;
            } else {
                u64 vaCe2Sem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG + 0x380ULL;
                gcl_rs_pb_emit_sem_execute(gslot, 6U, vaCe2Sem, Hw->Ce2PendingTag, 0x00001003U);
                ring[nextPut] = vaSlot | (6ULL << 42);
                nextPut = (nextPut + 1U) % 512U;
                Hw->Ce2SyncedOnGrTag = Hw->Ce2PendingTag;
            }
        }
        if (useVramPush && (!Hw->ChannelStateInit ||
                            Hw->ChannelStateLmemVa != Hw->LocalMemVa ||
                            Hw->ChannelStateLmemTpc != Hw->LocalMemPerTpc ||
                            Hw->ChannelStateTexGen != Hw->TexPoolGen)) {
            ULONG snw = GclEmitChannelState(Hw, gslot + 24);
            if (snw > 0U) {
                ring[nextPut] = (vaSlot + 96ULL) | ((u64)snw << 42);
                nextPut = (nextPut + 1U) % 512U;
            }
        }
        if (useVramPush) {
            ring[nextPut] = g->PushVa | ((u64)g->PushWords << 42);
        } else {
            ring[nextPut] = (GCL_CTRL_VA_BASE + 242ULL * GCL_PG) | ((u64)g->PushWords << 42);
        }
        nextPut = (nextPut + 1U) % 512U;
        gcl_rs_pb_emit_sem_execute(gslot + 8, 6U, vaSem, tag, 0x00100001U);
        ring[nextPut] = (vaSlot + 32ULL) | (6ULL << 42);
        nextPut = (nextPut + 1U) % 512U;
    }

    if (tag == 1U) *sem = 0;
    if (Hw->TlbDirty) { GclTlbInvalidate(Hw); Hw->TlbDirty = FALSE; }
    KeMemoryBarrier();
    if (Hw->LastWindow != selUserd) {
        MmioW32(Hw, GCL_WINDOW, selUserd);
        if (MmioR32(Hw, GCL_WINDOW) != selUserd) { ExReleaseFastMutex(&Hw->SubmitLock); return STATUS_DEVICE_HARDWARE_ERROR; }
        Hw->LastWindow = selUserd;
    }
    MmioW32(Hw, offUserd + GCL_GP_PUT, nextPut);
    _ReadWriteBarrier();
    MmioW32(Hw, GCL_DOORBELL, Hw->Runlist << 16);
    Hw->Put = nextPut;
    Hw->DataDirty = FALSE;
    Hw->LastReleaseWfi = TRUE;
    Hw->PendingTag = tag;
    g->LastTag = tag;
    Hw->GraphRingTag[rslot] = tag;
    if (!isPipelined) {
        Hw->Qmd0Init = FALSE;
        Hw->LastCodeVa = 0ULL;
        Hw->PushInit = FALSE;
        Hw->BankTag[0] = tag;
        Hw->NextBank = 1U;
    }
    GclPublishUmState(Hw);
    ExReleaseFastMutex(&Hw->SubmitLock);
    (void)qpcFreq; (void)deadline; (void)spins;
    return STATUS_SUCCESS;
}

VOID GclHwArenaReset(_Inout_ GCL_HW_CTX *Hw)
{
    if (!NT_SUCCESS(GclHwWaitPending(Hw))) return;
    Hw->CodeArenaChunk = 0U;
    Hw->CodeArenaOff = 0U;
    Hw->LastGraphHandle = 0U;
    Hw->LastCodeVa = 0ULL;
    Hw->LastCodePtr = NULL;
    Hw->LastCodeBytes = 0U;
    Hw->Qmd0Init = FALSE;
    Hw->PushInit = FALSE;
    Hw->ChannelStateInit = FALSE; Hw->LastReleaseWfi = FALSE;
    Hw->DataDirty = TRUE;
}

NTSTATUS GclHwSetConstBuf(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONG Slot,
    _In_reads_bytes_(Bytes) const VOID *Data,
    _In_ ULONG Bytes)
{
    ULONG maxBytes = (Slot == 3U) ? GCL_CB3_MAX_BYTES : GCL_CB4_MAX_BYTES;
    ULONGLONG dstVa = (Slot == 3U) ? GCL_CB3_EXT_VA : GCL_CB4_EXT_VA;
    PUCHAR sysCpu = (Slot == 3U) ? Hw->KernelCb3Buf.Cpu : Hw->KernelCb4Buf.Cpu;
    if (!Data || Bytes == 0U || Bytes > maxBytes) return STATUS_INVALID_PARAMETER;
    {
        NTSTATUS wst = GclHwWaitPending(Hw);
        if (!NT_SUCCESS(wst)) return wst;
    }
    if (Hw->CodeArenaVidPa && Hw->HwReady && Hw->CodeArenaBuf[0].Cpu && Hw->CodeArenaStagePt.Cpu) {
        PUCHAR dst = Hw->CodeArenaBuf[0].Cpu;
        NTSTATUS cst;
        if (!(Hw->CeReady && !Hw->CeDisabled)) {
            cst = GclHwEnsureCopyCode(Hw);
            if (!NT_SUCCESS(cst)) return cst;
        }
        RtlZeroMemory(dst, maxBytes);
        RtlCopyMemory(dst, Data, Bytes);
        KeMemoryBarrier();
        cst = GclHwCopyD2DEx(Hw, GCL_CODE_ARENA_STAGE_VA, dstVa, maxBytes, TRUE);
        if (!NT_SUCCESS(cst)) return cst;
    } else if (sysCpu) {
        RtlZeroMemory(sysCpu, maxBytes);
        RtlCopyMemory(sysCpu, Data, Bytes);
    } else {
        return STATUS_INSUFFICIENT_RESOURCES;
    }
    if (Slot == 3U) Hw->Cb3Bytes = Bytes;
    else Hw->Cb4Bytes = Bytes;
    Hw->DataDirty = TRUE;
    GclPublishUmState(Hw);
    KeMemoryBarrier();
    return STATUS_SUCCESS;
}

NTSTATUS GclHwSubmitBatchMeta(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_(Count) const GCL6_LAUNCH_EX *Items,
    _In_reads_(Count) const GCL_BATCH_META *Meta,
    _In_ ULONG Count)
{
    LONG rc;
    if (!Hw->HwReady) return STATUS_DEVICE_NOT_READY;
    if (!Items || !Meta || Count == 0 || Count > GCL_BATCH_SLOTS) return STATUS_INVALID_PARAMETER;
    Hw->LastGraphHandle = 0U;
    Hw->PendingLaunch = Items;
    Hw->PendingMeta = Meta;
    Hw->PendingBatchCount = Count;
    Hw->PendingCode = NULL;
    Hw->PendingCodeBytes = 0;
    Hw->PendingCb2 = NULL;
    Hw->PendingCb2Bytes = 0;
    rc = GclExecutePendingKernel(Hw);
    Hw->PendingMeta = NULL;
    Hw->PendingRc = rc;
    return (rc == 0) ? STATUS_SUCCESS : STATUS_UNSUCCESSFUL;
}

NTSTATUS GclHwSubmitBatch(
    _Inout_ GCL_HW_CTX *Hw,
    _In_reads_(Count) const GCL6_LAUNCH_EX *Items,
    _In_ ULONG Count,
    _In_reads_bytes_(CodeBytes) const UCHAR *Code,
    _In_ ULONG CodeBytes,
    _In_reads_bytes_opt_(Cb2Bytes) const UCHAR *Cb2,
    _In_ ULONG Cb2Bytes)
{
    LONG rc;
    if (!Hw->HwReady) return STATUS_DEVICE_NOT_READY;
    if (!Items || Count == 0 || Count > GCL_BATCH_SLOTS) return STATUS_INVALID_PARAMETER;
    {
        NTSTATUS wst = GclHwWaitPending(Hw);
        if (!NT_SUCCESS(wst)) return wst;
    }
    Hw->LastGraphHandle = 0U;

    /* WdfIoQueueDispatchSequential serializes all IOCTLs on this device; no FastMutex
     * IRQL raise/lower needed on the hot launch path. */
    Hw->PendingLaunch = Items;
    Hw->PendingMeta = NULL;
    Hw->PendingBatchCount = Count;
    Hw->PendingCode = Code;
    Hw->PendingCodeBytes = CodeBytes;
    Hw->PendingCb2 = Cb2;
    Hw->PendingCb2Bytes = Cb2Bytes;
    rc = GclExecutePendingKernel(Hw);
    Hw->PendingRc = rc;

    return (rc == 0) ? STATUS_SUCCESS : STATUS_UNSUCCESSFUL;
}

NTSTATUS GclHwFastLaunch(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ const GCL6_LAUNCH_EX *Launch,
    _In_reads_bytes_(CodeBytes) const UCHAR *Code,
    _In_ ULONG CodeBytes)
{
    u32 *cb  = (u32 *)Hw->KernelCbBuf.Cpu;
    u32 *qmd = (u32 *)Hw->KernelQmdBuf.Cpu;
    volatile u32 *sem = (volatile u32 *)Hw->KernelSemBuf.Cpu;
    u64 *ring = (u64 *)(Hw->ImageBuf.Cpu + 5U * GCL_PG);
    u32 tag;
    u32 nextPut;
    if (Hw->PendingTag || Hw->Ce2PendingTag) {
        NTSTATUS wst = GclHwWaitPending(Hw);
        if (!NT_SUCCESS(wst)) return wst;
    }
    Hw->LastGraphHandle = 0U;
    GclSyncFromUmState(Hw);
    tag = ++Hw->NextTag;
    nextPut = Hw->Put;
    u64 paUserd = Hw->ApAddr[1];
    u32 selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
    u32 offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
    u32 gx = Launch->grid[0] ? Launch->grid[0] : 1U;
    u32 gy = Launch->grid[1] ? Launch->grid[1] : 1U;
    u32 gz = Launch->grid[2] ? Launch->grid[2] : 1U;
    u32 bx = Launch->block[0] ? Launch->block[0] : 1U;
    u32 by = Launch->block[1] ? Launch->block[1] : 1U;
    u32 bz = Launch->block[2] ? Launch->block[2] : 1U;
    u32 barriers = 1U, carveHint = 0U;
    u32 regs = GclUnpackRegs(Launch->regs, &barriers, &carveHint);
    u32 pb = Launch->param_bytes;
    u64 deadline = 0ULL;
    u64 qpcFreq = Hw->QpcFreq ? (u64)Hw->QpcFreq : 10000000ULL;
    ULONG spins = 0U;

    if (!tag) { tag = ++Hw->NextTag; *sem = 0; }
    gcl_rs_qmd_patch_fast(
        cb, 20U, qmd, 64U, Launch->block, Launch->grid,
        GCL_CTRL_VA_BASE + 16ULL * GCL_PG, Hw->Boot0, Launch->regs,
        Hw->Cb3Bytes, Hw->Cb4Bytes, tag);
    (void)gx; (void)gy; (void)gz; (void)bx; (void)by; (void)bz; (void)barriers; (void)carveHint; (void)regs;
    if (pb && pb <= sizeof(Launch->params)) {
        RtlCopyMemory((PUCHAR)cb + 0x160, Launch->params, pb);
    }
    (void)Code; (void)CodeBytes;

    {
        ULONG fnw = GclEmitComputePush(Hw, (u32 *)Hw->KernelPushBuf.Cpu, GCL_CTRL_VA_BASE + 144ULL * GCL_PG);
        Hw->PushInit = FALSE;
        ring[nextPut] = (GCL_CTRL_VA_BASE + 208ULL * GCL_PG) | ((u64)fnw << 42);
    }
    nextPut = (nextPut + 1U) & 511U;

    if (Hw->TlbDirty) { GclTlbInvalidate(Hw); Hw->TlbDirty = FALSE; }
    KeMemoryBarrier();
    if (Hw->LastWindow != selUserd) {
        MmioW32(Hw, GCL_WINDOW, selUserd);
        if (MmioR32(Hw, GCL_WINDOW) != selUserd) return STATUS_DEVICE_HARDWARE_ERROR;
        Hw->LastWindow = selUserd;
    }
    MmioW32(Hw, offUserd + GCL_GP_PUT, nextPut);
    _ReadWriteBarrier();
    MmioW32(Hw, GCL_DOORBELL, Hw->Runlist << 16);
    Hw->Put = nextPut;

    while ((INT32)(*sem - tag) < 0) {
        if ((++spins & 511U) == 0U) {
            u64 now = (u64)KeQueryPerformanceCounter(NULL).QuadPart;
            if (!deadline) deadline = now + (qpcFreq * 3ULL);
            else if (now >= deadline) {
                GclCaptureHangDiag(Hw, tag, *sem);
                Hw->PendingRc = -110;
                Hw->PushInit = FALSE;
                Hw->Qmd0Init = FALSE;
                Hw->ChannelStateInit = FALSE; Hw->LastReleaseWfi = FALSE;
                Hw->LastGraphHandle = 0U;
                Hw->LastWindow = 0xFFFFFFFFU;
                Hw->TlbDirty = TRUE;
                GclPublishUmState(Hw);
                return STATUS_UNSUCCESSFUL;
            }
            if (spins >= 512U) YieldProcessor();
        }
    }
    Hw->PendingSemVal = tag;
    Hw->PendingRc = 0;
    GclPublishUmState(Hw);
    return STATUS_SUCCESS;
}

NTSTATUS GclHwSubmitKernel(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ const GCL6_LAUNCH_EX *Launch,
    _In_reads_bytes_(CodeBytes) const UCHAR *Code,
    _In_ ULONG CodeBytes,
    _In_reads_bytes_opt_(Cb2Bytes) const UCHAR *Cb2,
    _In_ ULONG Cb2Bytes)
{
    return GclHwSubmitBatch(Hw, Launch, 1U, Code, CodeBytes, Cb2, Cb2Bytes);
}

VOID GclHwReadTelemetry(_Inout_ GCL_HW_CTX *Hw, _Out_writes_(6) ULONGLONG Out[6])
{
    ULONG rawTsens = 0U, rawT0 = 0U, pwmDiv = 0U, pwmAct = 0U, rawGpcPll = 0U, rawMpll = 0U, rawPgraph = 0U;
    BOOLEAN pending = FALSE;
    RtlZeroMemory(Out, 6U * sizeof(ULONGLONG));
    if (Hw->Bar0 && Hw->Bar0Len >= 0x410000U) {
        rawTsens  = READ_REGISTER_ULONG((volatile ULONG *)(Hw->Bar0 + 0x020460U));
        rawT0     = READ_REGISTER_ULONG((volatile ULONG *)(Hw->Bar0 + 0x020400U));
        pwmDiv    = READ_REGISTER_ULONG((volatile ULONG *)(Hw->Bar0 + 0x0200d8U));
        pwmAct    = READ_REGISTER_ULONG((volatile ULONG *)(Hw->Bar0 + 0x0200dcU));
        rawGpcPll = READ_REGISTER_ULONG((volatile ULONG *)(Hw->Bar0 + 0x00137004U));
        rawMpll   = READ_REGISTER_ULONG((volatile ULONG *)(Hw->Bar0 + 0x00132004U));
        rawPgraph = READ_REGISTER_ULONG((volatile ULONG *)(Hw->Bar0 + 0x00400700U));
        pending   = GclHwIsPending(Hw);
        gcl_rs_hw_decode_telemetry(
            rawTsens, rawT0, pwmDiv, pwmAct, rawGpcPll, rawMpll, rawPgraph,
            pending ? 1U : 0U, Hw->VmWords[43], Hw->VmWords[44], Out);
    } else {
        Out[0] = ((ULONGLONG)Hw->VmWords[43] << 32);
        Out[5] = ((ULONGLONG)Hw->VmWords[44] << 32);
    }
}

int GclWinRmTake(void *port, u32 *cmd, u8 **buf, u32 *len)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)port;
    if (!Hw || !Hw->RmReqBuf || Hw->StopRequested) return 0;
    if (InterlockedCompareExchange(&Hw->RmPending, 2, 1) != 1) return 0;
    if (cmd) *cmd = Hw->RmCmd;
    if (buf) *buf = Hw->RmReqBuf;
    if (len) *len = Hw->RmLen;
    return 1;
}

void GclWinRmDone(void *port, INT32 rc, u32 nv_status, u32 out_len)
{
    GCL_HW_CTX *Hw = (GCL_HW_CTX *)port;
    if (!Hw) return;
    Hw->RmRc = rc;
    Hw->RmNvStatus = nv_status;
    Hw->RmOutLen = out_len;
    KeMemoryBarrier();
    InterlockedExchange(&Hw->RmPending, 0);
    KeSetEvent(&Hw->RmDoneEvent, IO_NO_INCREMENT, FALSE);
}

NTSTATUS GclHwRmControl(_Inout_ GCL_HW_CTX *Hw, _In_ ULONG Cmd, _Inout_updates_bytes_opt_(ParamBytes) PVOID Params, _In_ ULONG ParamBytes, _Out_ ULONG *OutNvStatus, _Out_opt_ ULONG *OutLen)
{
    LARGE_INTEGER to;
    NTSTATUS wst;
    if (OutNvStatus) *OutNvStatus = 0U;
    if (OutLen) *OutLen = 0U;
    if (!Hw || !Hw->HwReady || Hw->StopRequested || !Hw->RmReqBuf) return STATUS_DEVICE_NOT_READY;
    if (ParamBytes > GCL6_RM_MAX_PARAMS) return STATUS_INVALID_PARAMETER;
    if (ParamBytes > 0U && !Params) return STATUS_INVALID_PARAMETER;
    if (InterlockedCompareExchange(&Hw->RmPending, 1, 0) != 0) return STATUS_DEVICE_BUSY;
    KeClearEvent(&Hw->RmDoneEvent);
    Hw->RmCmd = Cmd;
    Hw->RmLen = ParamBytes;
    Hw->RmOutLen = 0U;
    Hw->RmNvStatus = 0U;
    Hw->RmRc = 0;
    if (ParamBytes > 0U) RtlCopyMemory(Hw->RmReqBuf + 24U, Params, ParamBytes);
    KeMemoryBarrier();
    KeSetEvent(&Hw->WorkEvent, IO_NO_INCREMENT, FALSE);
    to.QuadPart = -70000000LL; /* 7s wait > 4s kernel RM deadline */
    wst = KeWaitForSingleObject(&Hw->RmDoneEvent, Executive, KernelMode, FALSE, &to);
    if (wst != STATUS_SUCCESS) {
        if (InterlockedCompareExchange(&Hw->RmPending, 0, 1) == 1) {
            return STATUS_IO_TIMEOUT;
        }
        wst = KeWaitForSingleObject(&Hw->RmDoneEvent, Executive, KernelMode, FALSE, &to);
        if (wst != STATUS_SUCCESS) return STATUS_IO_TIMEOUT;
    }
    if (OutNvStatus) *OutNvStatus = Hw->RmNvStatus;
    if (OutLen) *OutLen = Hw->RmOutLen;
    if (Hw->RmRc != 0) return (Hw->RmRc == -110) ? STATUS_IO_TIMEOUT : STATUS_UNSUCCESSFUL;
    if (ParamBytes > 0U && Hw->RmOutLen > 0U) {
        ULONG cp = (Hw->RmOutLen < ParamBytes) ? Hw->RmOutLen : ParamBytes;
        RtlCopyMemory(Params, Hw->RmReqBuf + 24U, cp);
    }
    return STATUS_SUCCESS;
}

NTSTATUS GclHwMediaPing(_Inout_ GCL_HW_CTX *Hw, _In_ BOOLEAN IsEnc, _Out_opt_ ULONG *OutTag, _Out_opt_ ULONG *OutDb)
{
    BOOLEAN ready = IsEnc ? Hw->NvencReady : Hw->NvdecReady;
    u32 rl = IsEnc ? Hw->NvencRunlist : Hw->NvdecRunlist;
    u32 cls = IsEnc ? (Hw->NvencClass ? Hw->NvencClass : 0xc7b7U) : (Hw->NvdecClass ? Hw->NvdecClass : 0xc7b0U);
    ULONG *dbPtr = IsEnc ? &Hw->NvencDb : &Hw->NvdecDb;
    ULONG *putPtr = IsEnc ? &Hw->NvencPut : &Hw->NvdecPut;
    ULONG *tagPtr = IsEnc ? &Hw->NvencNextTag : &Hw->NvdecNextTag;
    u64 *userdPtr = IsEnc ? &Hw->NvencUserdPa : &Hw->NvdecUserdPa;
    GCL_DMA_BUF *ringBuf = IsEnc ? &Hw->NvencRingBuf : &Hw->NvdecRingBuf;
    ULONG semOff = IsEnc ? 0x3e0U : 0x3c0U;
    ULONG pushOff = IsEnc ? (21U * GCL_PG) : (20U * GCL_PG);
    u64 vaPush = GCL_CTRL_VA_BASE + (IsEnc ? 229ULL : 228ULL) * GCL_PG;
    u64 vaSem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG + (u64)semOff;
    volatile u32 *sem;
    u64 *ring;
    u32 *push;
    u32 nw = 0U, tag, nextPut;
    u64 paUserd;
    u32 selUserd, offUserd;

    if (!Hw || !Hw->HwReady || !ready || !ringBuf->Cpu || !Hw->KernelSemBuf.Cpu || !Hw->KernelPushBuf.Cpu) {
        return STATUS_NOT_SUPPORTED;
    }
    if (OutTag) *OutTag = 0U;
    if (OutDb) *OutDb = 0U;
    ExAcquireFastMutex(&Hw->SubmitLock);
    if (*userdPtr == 0ULL) {
        *userdPtr = Hw->ApAddr[1] + (IsEnc ? 24576ULL : 16384ULL);
    }
    paUserd = *userdPtr;
    selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
    offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
    sem = (volatile u32 *)(Hw->KernelSemBuf.Cpu + semOff);
    ring = (u64 *)ringBuf->Cpu;
    push = (u32 *)(Hw->KernelPushBuf.Cpu + pushOff);
    tag = ++(*tagPtr);
    if (!tag) { tag = ++(*tagPtr); *sem = 0U; }
    nextPut = *putPtr;

    (void)cls;
    /* Pure C56F host SEM_EXECUTE RELEASE | WFI_EN (works on any channel/runlist) */
    nw += gcl_rs_pb_emit_sem_execute(push + nw, 6U, vaSem, tag, 0x00100001U);

    ring[nextPut] = vaPush | ((u64)nw << 42);
    nextPut = (nextPut + 1U) % 512U;
    if (Hw->TlbDirty) { GclTlbInvalidate(Hw); Hw->TlbDirty = FALSE; }
    KeMemoryBarrier();
    if (Hw->LastWindow != selUserd) {
        MmioW32(Hw, GCL_WINDOW, selUserd);
        Hw->LastWindow = selUserd;
    }

    if ((*dbPtr & 0x80000000U) == 0U) {
        u32 uoffs[2] = { 0U, 512U };
        u32 ui, ci, found = 0U;
        GclTlbInvalidate(Hw);
        for (ui = 0U; ui < 2U && !found; ui++) {
            u32 uo = uoffs[ui];
            MmioW32(Hw, offUserd + uo + GCL_GP_PUT, nextPut);
            (void)MmioR32(Hw, offUserd + uo + GCL_GP_PUT);
            _ReadWriteBarrier();
            for (ci = 0U; ci < 8U && !found; ci++) {
                u32 tok = (rl << 16) | ci;
                u32 sp;
                MmioW32(Hw, GCL_DOORBELL, tok);
                for (sp = 0U; sp < 1500U; sp++) {
                    if ((INT32)(*sem - tag) >= 0) {
                        *userdPtr += (u64)uo;
                        *dbPtr = 0x80000000U | tok;
                        found = 1U;
                        break;
                    }
                    KeStallExecutionProcessor(5U);
                }
            }
            if (!found) {
                /* Pack gpGet/gpPut/rl into OutDb for instant hardware diagnostics */
                u32 gget = MmioR32(Hw, offUserd + uo + GCL_GP_GET);
                u32 gput = MmioR32(Hw, offUserd + uo + GCL_GP_PUT);
                if (OutDb && ui == 0U) *OutDb = ((rl & 0xffU) << 24) | ((gput & 0xffU) << 16) | ((gget & 0xffU) << 8) | (*sem & 0xffU);
                MmioW32(Hw, offUserd + uo + GCL_GP_PUT, 0U);
            }
        }
        *putPtr = nextPut;
        if (OutTag) *OutTag = *sem;
        if (found && OutDb) *OutDb = *dbPtr;
        ExReleaseFastMutex(&Hw->SubmitLock);
        return found ? STATUS_SUCCESS : STATUS_IO_TIMEOUT;
    } else {
        u32 sp;
        MmioW32(Hw, offUserd + GCL_GP_PUT, nextPut);
        _ReadWriteBarrier();
        MmioW32(Hw, GCL_DOORBELL, *dbPtr & 0x7FFFFFFFU);
        *putPtr = nextPut;
        for (sp = 0U; sp < 50000U; sp++) {
            if ((INT32)(*sem - tag) >= 0) {
                if (OutTag) *OutTag = *sem;
                if (OutDb) *OutDb = *dbPtr;
                ExReleaseFastMutex(&Hw->SubmitLock);
                return STATUS_SUCCESS;
            }
            KeStallExecutionProcessor(5U);
        }
        if (OutTag) *OutTag = *sem;
        if (OutDb) *OutDb = *dbPtr;
        ExReleaseFastMutex(&Hw->SubmitLock);
        return STATUS_IO_TIMEOUT;
    }
}

NTSTATUS GclHwMediaSubmit(_Inout_ GCL_HW_CTX *Hw, _In_ BOOLEAN IsEnc, _In_reads_(WordCount) const ULONG *Words, _In_ ULONG WordCount, _Out_opt_ ULONG *OutTag, _Out_writes_opt_(4) ULONGLONG *OutDiag)
{
    BOOLEAN ready = IsEnc ? Hw->NvencReady : Hw->NvdecReady;
    ULONG *dbPtr = IsEnc ? &Hw->NvencDb : &Hw->NvdecDb;
    ULONG *putPtr = IsEnc ? &Hw->NvencPut : &Hw->NvdecPut;
    ULONG *tagPtr = IsEnc ? &Hw->NvencNextTag : &Hw->NvdecNextTag;
    u64 *userdPtr = IsEnc ? &Hw->NvencUserdPa : &Hw->NvdecUserdPa;
    GCL_DMA_BUF *ringBuf = IsEnc ? &Hw->NvencRingBuf : &Hw->NvdecRingBuf;
    ULONG semOff = IsEnc ? 0x3e0U : 0x3c0U;
    ULONG pushOff = IsEnc ? (21U * GCL_PG) : (20U * GCL_PG);
    u64 vaPush = GCL_CTRL_VA_BASE + (IsEnc ? 229ULL : 228ULL) * GCL_PG;
    u64 vaSem = GCL_CTRL_VA_BASE + 12ULL * GCL_PG + (u64)semOff;
    volatile u32 *sem;
    u64 *ring;
    u32 *push;
    u32 nw = 0U, tag, nextPut, sp;
    u64 paUserd;
    u32 selUserd, offUserd;

    if (!Hw || !Hw->HwReady || !ready || !Words || WordCount == 0U || WordCount > 512U || !ringBuf->Cpu || !Hw->KernelSemBuf.Cpu || !Hw->KernelPushBuf.Cpu) {
        return STATUS_INVALID_PARAMETER;
    }
    /* Ensure doorbell is calibrated first using proven C56F host ping */
    if ((*dbPtr & 0x80000000U) == 0U) {
        NTSTATUS pst = GclHwMediaPing(Hw, IsEnc, NULL, NULL);
        if (!NT_SUCCESS(pst)) return pst;
    }
    if (OutTag) *OutTag = 0U;
    u64 mediaMode = OutDiag ? OutDiag[0] : 0ULL;
    if (OutDiag) { OutDiag[0] = 0ULL; OutDiag[1] = 0ULL; OutDiag[2] = 0ULL; OutDiag[3] = 0ULL; }
    ExAcquireFastMutex(&Hw->SubmitLock);
    paUserd = *userdPtr;
    selUserd = (u32)((paUserd & ~(u64)(1048576ULL - 1ULL)) >> 16);
    offUserd = GCL_APERTURE + (u32)(paUserd & (1048576ULL - 1ULL));
    sem = (volatile u32 *)(Hw->KernelSemBuf.Cpu + semOff);
    ring = (u64 *)ringBuf->Cpu;
    push = (u32 *)(Hw->KernelPushBuf.Cpu + pushOff);
    tag = ++(*tagPtr);
    if (!tag) { tag = ++(*tagPtr); *sem = 0U; }
    nextPut = *putPtr;

    RtlCopyMemory(push, Words, (SIZE_T)WordCount * sizeof(ULONG));
    nw = WordCount;
    /* Append guaranteed host-coherent C56F_SEM_EXECUTE completion release */
    nw += gcl_rs_pb_emit_sem_execute(push + nw, 6U, vaSem, tag, (mediaMode == 1ULL) ? 0x00000001U : 0x00100001U);

    ring[nextPut] = vaPush | ((u64)nw << 42);
    nextPut = (nextPut + 1U) % 512U;
    if (Hw->TlbDirty) { GclTlbInvalidate(Hw); Hw->TlbDirty = FALSE; }
    KeMemoryBarrier();
    if (Hw->LastWindow != selUserd) {
        MmioW32(Hw, GCL_WINDOW, selUserd);
        Hw->LastWindow = selUserd;
    }
    MmioW32(Hw, offUserd + GCL_GP_PUT, nextPut);
    _ReadWriteBarrier();
    MmioW32(Hw, GCL_DOORBELL, *dbPtr & 0x7FFFFFFFU);
    *putPtr = nextPut;

    for (sp = 0U; sp < 100000U; sp++) {
        if ((INT32)(*sem - tag) >= 0) {
            if (OutTag) *OutTag = *sem;
            if (OutDiag && mediaMode == 1ULL) {
                u32 flcBase = IsEnc ? 0x1c8000U : 0x848000U;
                KeStallExecutionProcessor(5000U);
                OutDiag[0] = ((u64)MmioR32(Hw, offUserd + GCL_GP_GET) << 32) | (u64)MmioR32(Hw, offUserd + GCL_GP_PUT);
                OutDiag[1] = ((u64)MmioR32(Hw, 0x000200U) << 32) | (u64)MmioR32(Hw, 0x000600U);
                OutDiag[2] = ((u64)MmioR32(Hw, flcBase + 0x040U) << 32) | (u64)MmioR32(Hw, flcBase + 0x104U);
                OutDiag[3] = ((u64)MmioR32(Hw, flcBase + 0x100U) << 32) | (u64)MmioR32(Hw, flcBase + 0x008U);
            }
            ExReleaseFastMutex(&Hw->SubmitLock);
            return STATUS_SUCCESS;
        }
        KeStallExecutionProcessor(5U);
    }
    if (OutTag) *OutTag = *sem;
    if (OutDiag) {
        u32 gpGet = MmioR32(Hw, offUserd + GCL_GP_GET);
        u32 gpPut = MmioR32(Hw, offUserd + GCL_GP_PUT);
        u32 dPut  = MmioR32(Hw, offUserd + 0x40U);
        u32 dGet  = MmioR32(Hw, offUserd + 0x44U);
        u32 pfifo = MmioR32(Hw, 0x002100U);
        u32 pbdma = 0U;
        u32 pi;
        u32 flcBase = IsEnc ? 0x1c8000U : 0x848000U;
        u32 flcCpu = MmioR32(Hw, flcBase + 0x100U);
        u32 flcMbox0 = MmioR32(Hw, flcBase + 0x040U);
        u32 flcBootv = MmioR32(Hw, flcBase + 0x104U);
        u32 pmcEn = MmioR32(Hw, 0x000200U);
        u32 pmcDev = MmioR32(Hw, 0x000600U);
        u32 decProbe = 0U;
        (void)pi; (void)dPut; (void)dGet; (void)pfifo; (void)pbdma;
        if (!IsEnc) {
            static const u32 bases[6] = { 0x848000U, 0x84c000U, 0x838000U, 0x820000U, 0x1c0000U, 0x1c4000U };
            u32 bi;
            for (bi = 0U; bi < 6U; bi++) {
                u32 v = MmioR32(Hw, bases[bi] + 0x100U);
                if ((v & 0xffff0000U) != 0xbadf0000U) {
                    decProbe = (bases[bi] & 0x00fff000U) | (v & 0x00000fffU);
                    flcCpu = v;
                    flcMbox0 = MmioR32(Hw, bases[bi] + 0x040U);
                    flcBootv = MmioR32(Hw, bases[bi] + 0x104U);
                    break;
                }
            }
        }
        if (mediaMode == 3ULL && Hw->LibBuf.Cpu) {
            const u8 *msgQ = Hw->LibBuf.Cpu + (115U * GCL_PG);
            u32 msgW = *(const volatile u32 *)(msgQ + 16U);
            u32 msgR = *(const volatile u32 *)(msgQ + 32U);
            OutDiag[0] = ((u64)msgW << 32) | (u64)msgR;
            OutDiag[1] = ((u64)Hw->VmWords[47] << 32) | (u64)Hw->VmWords[46]; /* lastFn | asyncCnt */
            OutDiag[2] = ((u64)Hw->VmWords[49] << 32) | (u64)Hw->VmWords[48]; /* lastXid | rcCnt */
            OutDiag[3] = (u64)Hw->VmWords[50];                                /* lastChid */
        } else if (mediaMode == 2ULL && Hw->LibBuf.Cpu) {
            const u8 *msgQ = Hw->LibBuf.Cpu + (115U * GCL_PG);
            u32 msgW = *(const volatile u32 *)(msgQ + 16U);
            u32 msgR = *(const volatile u32 *)(msgQ + 32U);
            u32 last = (msgW + 62U) % 63U;
            const u32 *sl = (const u32 *)(msgQ + ((1U + last) * GCL_PG));
            /* Dump last unread VRPC event: sl[15]=fn, sl[14]=len, sl[19..24]=payload */
            OutDiag[0] = ((u64)msgW << 32) | (u64)msgR;
            OutDiag[1] = ((u64)sl[14] << 32) | (u64)sl[15];
            OutDiag[2] = ((u64)sl[20] << 32) | (u64)sl[21];
            OutDiag[3] = ((u64)sl[22] << 32) | (u64)sl[23];
        } else {
            OutDiag[0] = ((u64)gpGet << 32) | (u64)gpPut;
            OutDiag[1] = ((u64)pmcEn << 32) | (u64)pmcDev;
            OutDiag[2] = ((u64)flcMbox0 << 32) | (u64)flcBootv;
            OutDiag[3] = ((u64)flcCpu << 32) | (u64)decProbe;
        }
    }
    ExReleaseFastMutex(&Hw->SubmitLock);
    return STATUS_IO_TIMEOUT;
}

NTSTATUS GclHwSetTexEntry(
    _Inout_ GCL_HW_CTX *Hw,
    _In_ ULONG TicIdx,
    _In_ ULONG TscIdx,
    _In_reads_bytes_(32) const VOID *Tic,
    _In_reads_bytes_(32) const VOID *Tsc)
{
    if (!Hw || !Hw->TexPoolBuf.Cpu || TicIdx >= 1024U || TscIdx >= 256U) return STATUS_INVALID_PARAMETER;
    ExAcquireFastMutex(&Hw->SubmitLock);
    if (Tic) RtlCopyMemory(Hw->TexPoolBuf.Cpu + (SIZE_T)TicIdx * 32U, Tic, 32U);
    if (Tsc) RtlCopyMemory(Hw->TexPoolBuf.Cpu + 0x8000U + (SIZE_T)TscIdx * 32U, Tsc, 32U);
    KeMemoryBarrier();
    Hw->TexPoolGen++;
    Hw->ChannelStateInit = FALSE; Hw->LastReleaseWfi = FALSE;
    Hw->DataDirty = TRUE;
    GclPublishUmState(Hw);
    ExReleaseFastMutex(&Hw->SubmitLock);
    return STATUS_SUCCESS;
}
NTSTATUS GclHwResetChannel(_Inout_ GCL_HW_CTX *Hw)
{
    BOOLEAN needFullRestart = FALSE;
    if (!Hw) return STATUS_INVALID_PARAMETER;
    ExAcquireFastMutex(&Hw->SubmitLock);
    GclSyncFromUmState(Hw);
    if (Hw->Bar0 && Hw->Bar0Len >= 0x410000U) {
        ULONG grSt = MmioR32(Hw, 0x400700U);
        ULONG grExc = MmioR32(Hw, 0x400100U);
        if (grExc) MmioW32(Hw, 0x400100U, grExc);
        /* Preserve PGRAPH INTR_EN (0x400138) & FIFO (0x400500); only clear active exception latches */
        if (grSt != 0U || Hw->PendingRc == -110) {
            needFullRestart = TRUE;
        }
    }
    if (!needFullRestart && Hw->KernelSemBuf.Cpu) {
        *(volatile u32 *)Hw->KernelSemBuf.Cpu = Hw->NextTag;
        *(volatile u32 *)(Hw->KernelSemBuf.Cpu + 0x380) = Hw->Ce2NextTag;
    }
    Hw->PendingTag = 0U;
    Hw->NextBank = 0U;
    Hw->BankTag[0] = 0U;
    Hw->BankTag[1] = 0U;
    Hw->Ce2PendingTag = 0U;
    if (!needFullRestart) Hw->Ce2SyncedOnGrTag = Hw->Ce2NextTag;
    Hw->PendingRc = 0;
    Hw->Qmd0Init = FALSE;
    Hw->PushInit = FALSE;
    Hw->ChannelStateInit = FALSE; Hw->LastReleaseWfi = FALSE;
    Hw->LastGraphHandle = 0U;
    RtlZeroMemory(Hw->CeRingTag, sizeof(Hw->CeRingTag));
    RtlZeroMemory(Hw->Ce2RingTag, sizeof(Hw->Ce2RingTag));
    RtlZeroMemory(Hw->GraphRingTag, sizeof(Hw->GraphRingTag));
    Hw->GraphRingNext = 0U;
    {
        ULONG gi;
        for (gi = 0U; gi < GCL_MAX_GRAPHS; gi++) Hw->Graphs[gi].LastTag = 0U;
    }
    GclPublishUmState(Hw);
    ExReleaseFastMutex(&Hw->SubmitLock);

    if (needFullRestart) {
        /* Safe non-destructive reset: never free DMA buffers while user-mode UM GPFIFO mappings exist */
        ExAcquireFastMutex(&Hw->SubmitLock);
        GclTlbInvalidate(Hw);
        Hw->TlbDirty = FALSE;
        Hw->CeDisabled = FALSE;
        Hw->Ce2Disabled = FALSE;
        GclPublishUmState(Hw);
        ExReleaseFastMutex(&Hw->SubmitLock);
    }
    return STATUS_SUCCESS;
}

VOID GclHwReleaseAllBigPts(_Inout_ GCL_HW_CTX *Hw)
{
    ULONG p1, p0;
    BOOLEAN anyFreed = FALSE;
    if (!Hw || !Hw->HwReady) return;
    if (!NT_SUCCESS(GclHwWaitPending(Hw))) return;
    for (p1 = 0U; p1 < GCL_BIG_PDE1_COUNT; p1++) {
        if (!Hw->BigPts[p1] || !Hw->BigPde0[p1].Cpu) continue;
        for (p0 = 0U; p0 < 256U; p0++) {
            GCL_DMA_BUF oldPt;
            RtlZeroMemory(&oldPt, sizeof(oldPt));
            ExAcquireFastMutex(&Hw->SubmitLock);
            if (Hw->BigPts[p1] && Hw->BigPts[p1][p0].Cpu) {
                ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 0U] = 0ULL;
                ((u64 *)Hw->BigPde0[p1].Cpu)[p0 * 2U + 1U] = 0ULL;
                oldPt = Hw->BigPts[p1][p0];
                RtlZeroMemory(&Hw->BigPts[p1][p0], sizeof(GCL_DMA_BUF));
                Hw->TlbDirty = TRUE;
                anyFreed = TRUE;
            }
            ExReleaseFastMutex(&Hw->SubmitLock);
            if (oldPt.Handle) GclFreeDma(&oldPt);
        }
    }
    if (anyFreed) {
        ExAcquireFastMutex(&Hw->SubmitLock);
        KeMemoryBarrier();
        GclTlbInvalidate(Hw);
        Hw->TlbDirty = FALSE;
        GclPublishUmState(Hw);
        ExReleaseFastMutex(&Hw->SubmitLock);
    }
}

VOID GclHwStop(_Inout_ GCL_HW_CTX *Hw)
{
    ULONG i;
    GclHwWaitPending(Hw);
    if (Hw->BootStarted && Hw->WorkerThread) {
        Hw->StopRequested = TRUE;
        KeSetEvent(&Hw->StopEvent, IO_NO_INCREMENT, FALSE);
        KeWaitForSingleObject(Hw->WorkerThread, Executive, KernelMode, FALSE, NULL);
        ObDereferenceObject(Hw->WorkerThread);
        Hw->WorkerThread = NULL;
    }
    if (Hw->LocalMemVa || Hw->LocalMemChunks) {
        GclHwFreeLocalMemBacking(Hw);
    }
    for (i = 0; i < GCL_BIG_PDE1_COUNT; i++) {
        if (Hw->BigPts[i]) {
            ULONG j;
            for (j = 0; j < 256U; j++) GclFreeDma(&Hw->BigPts[i][j]);
            ExFreePoolWithTag(Hw->BigPts[i], 'tPgB');
            Hw->BigPts[i] = NULL;
        }
        GclFreeDma(&Hw->BigPde0[i]);
    }
    for (i = 0; i < Hw->RxChunkCount; i++) GclFreeDma(&Hw->RxChunks[i]);
    for (i = 0; i < GCL_MAX_USER_PTS; i++) GclFreeDma(&Hw->UserPts[i]);
    for (i = 0; i < 3; i++) GclFreeDma(&Hw->CopyBuf[i]);
    GclFreeDma(&Hw->KernelCodeBuf);
    GclFreeDma(&Hw->KernelCbBuf);
    GclFreeDma(&Hw->KernelCb2Buf);
    GclFreeDma(&Hw->KernelCb3Buf);
    GclFreeDma(&Hw->KernelCb4Buf);
    GclFreeDma(&Hw->TexPoolBuf);
    GclFreeDma(&Hw->CtrlExtPde0);
    GclFreeDma(&Hw->CtrlExtPts[0]);
    GclFreeDma(&Hw->CtrlExtPts[1]);
    for (i = 0; i < GCL_CODE_ARENA_CHUNKS; i++) {
        GclFreeDma(&Hw->CodeArenaBuf[i]);
        GclFreeDma(&Hw->CodeArenaPts[i]);
    }
    GclFreeDma(&Hw->CodeArenaStagePt);
    GclFreeDma(&Hw->CtrlExtPts[2]);
    GclFreeDma(&Hw->KernelQmdBuf);
    GclFreeDma(&Hw->KernelPushBuf);
    GclFreeDma(&Hw->KernelSemBuf);
    GclFreeDma(&Hw->NvencRingBuf);
    GclFreeDma(&Hw->NvdecRingBuf);
    GclFreeDma(&Hw->Ce2RingBuf);
    GclFreeDma(&Hw->ChannelBuf);
    GclFreeDma(&Hw->MethodBuf);
    GclFreeDma(&Hw->GrBuf);
    GclFreeDma(&Hw->ImageBuf);
    GclFreeDma(&Hw->RootBuf);
    GclFreeDma(&Hw->FrtsBuf);
    GclFreeDma(&Hw->FlushBuf);
    GclFreeDma(&Hw->BootBuf);
    GclFreeDma(&Hw->LibBuf);

    for (i = 0; i < GCL_MAX_GRAPHS; i++) {
        if (Hw->Graphs[i].PushCpu) { ExFreePoolWithTag(Hw->Graphs[i].PushCpu, 'g6DP'); Hw->Graphs[i].PushCpu = NULL; }
    }
    if (Hw->StagingCpu) { ExFreePoolWithTag(Hw->StagingCpu, 'gStG'); Hw->StagingCpu = NULL; }
    if (Hw->GrSaved)  ExFreePoolWithTag(Hw->GrSaved, 'rGlG');
    if (Hw->RmReqBuf) { ExFreePoolWithTag(Hw->RmReqBuf, 'mRmG'); Hw->RmReqBuf = NULL; }
    if (Hw->TmpCpu)   ExFreePoolWithTag(Hw->TmpCpu, 'tMpG');
    if (Hw->LeafCpu)  ExFreePoolWithTag(Hw->LeafCpu, 'fLkG');
    if (Hw->WorkCpu)  ExFreePoolWithTag(Hw->WorkCpu, 'wLkG');
    if (Hw->FwPair)   ExFreePoolWithTag(Hw->FwPair, 'wFpG');
    if (Hw->Sec2[1])  ExFreePoolWithTag(Hw->Sec2[1], 's2G1');
    if (Hw->Sec2[0])  ExFreePoolWithTag(Hw->Sec2[0], 's2G0');
    if (Hw->RxWs)     ExFreePoolWithTag(Hw->RxWs, 'wRxG');
    if (Hw->WprReq)   ExFreePoolWithTag(Hw->WprReq, 'wRpW');
    if (Hw->FwBooter[1]) ExFreePoolWithTag(Hw->FwBooter[1], 'wFlG');
    if (Hw->FwBooter[0]) ExFreePoolWithTag(Hw->FwBooter[0], 'wFlG');
    if (Hw->FwLoader) ExFreePoolWithTag(Hw->FwLoader, 'wFlG');
    if (Hw->FwGsp)    ExFreePoolWithTag(Hw->FwGsp, 'wFlG');
    if (Hw->Bios)     ExFreePoolWithTag(Hw->Bios, 'sBoG');
}