//! Virtual Intel Xe2 (Battlemage B570/B580/Pro B60/Pro B70) & Xe3P (Crescent Island D270
//! 160вЂ“480 GiB) hardware emulator implementing [`XeBackend`].
//!
//! Exercises the real freestanding `no_std` hardware control layer (`kernel/intel_xe.rs`):
//! - 4-level (48-bit) and 5-level (57-bit) PPGTT page tables with 4K / 64K / 2M / 1G PTEs
//! - Sparse on-demand physical memory supporting >480 GiB virtual VRAM without huge host RAM
//! - GuC v70 CTB H2G/G2H ring framing & LRC descriptors for CCS and BCS engines
//! - Real Intel Xe DWORD packet emission & decode/execution:
//!   `COMPUTE_WALKER` (40 DW), `BCS_MEM_COPY` (10 DW), `BCS_MEM_SET` (7 DW),
//!   `PIPE_CONTROL` (6 DW), `MI_FLUSH_DW` (5 DW), `MI_SEMAPHORE_WAIT` (5 DW),
//!   `MI_STORE_DATA_IMM` (5 DW), `MI_BATCH_BUFFER_START` (3 DW), `MI_BATCH_BUFFER_END` (1 DW).

#[path = "../../../kernel/intel_xe.rs"]
pub mod intel_xe;

use std::collections::BTreeMap;

use intel_xe::{
    BCS_MEM_COPY_DWORDS, BCS_MEM_SET_DWORDS, COMPUTE_WALKER_DWORDS, GUC_ACTION_H2G_REGISTER_CONTEXT,
    GUC_ACTION_H2G_SCHED_CONTEXT, MI_BATCH_BUFFER_END_DWORDS, MI_FLUSH_DW_DWORDS,
    MI_SEMAPHORE_WAIT_DWORDS, MI_SEMAPHORE_SAD_GTE, MI_STORE_DATA_IMM_DWORDS, PIPE_CONTROL_DWORDS,
    PpgttIndices, XE_CMD_BCS_MEM_COPY_HDR, XE_CMD_BCS_MEM_SET_HDR, XE_CMD_COMPUTE_WALKER_HDR,
    XE_CMD_MI_BATCH_BUFFER_END, XE_CMD_MI_BATCH_BUFFER_START_OP, XE_CMD_MI_FLUSH_DW_HDR,
    XE_CMD_MI_NOOP, XE_CMD_MI_SEMAPHORE_WAIT_OP, XE_CMD_MI_STORE_DATA_IMM_HDR,
    XE_CMD_PIPE_CONTROL_HDR, XE_ENGINE_CLASS_BCS, XE_ENGINE_CLASS_CCS, XE_PAGE_SHIFT_1G,
    XE_PAGE_SHIFT_2M, XE_PAGE_SHIFT_4K, XE_PAGE_SHIFT_64K, XE_VA_BITS_48, XE_VA_BITS_57,
    XeComputeWalkerSpec, xe_decode_pte, xe_emit_bcs_mem_copy, xe_emit_bcs_mem_set,
    xe_emit_compute_walker, xe_emit_mi_batch_buffer_end, xe_emit_mi_flush_dw,
    xe_emit_mi_semaphore_wait, xe_emit_mi_store_data_imm, xe_emit_pipe_control,
    xe_guc_ctb_decode, xe_guc_ctb_encode_g2h, xe_guc_ctb_encode_h2g, xe_guc_lrc_desc,
    xe_encode_pte,
};

use crate::level_zero::{
    GIB, RecordedCommand, ZE_DEVICE_P2P_PROPERTY_FLAG_ACCESS,
    ZE_DEVICE_P2P_PROPERTY_FLAG_ATOMICS, ZE_DEVICE_P2P_PROPERTY_FLAG_XELINK, XeBackend,
    XeDeviceDescriptor, ZeMemoryType, ZeResult,
};

const PAGE_4K: u64 = 1 << XE_PAGE_SHIFT_4K;
const PAGE_64K: u64 = 1 << XE_PAGE_SHIFT_64K;
const PAGE_2M: u64 = 1 << XE_PAGE_SHIFT_2M;
const PAGE_1G: u64 = 1 << XE_PAGE_SHIFT_1G;
const SCRATCH_APERTURE_SIZE: u64 = 0x10_0000; // 1 MiB per virtual device
const SCRATCH_BATCH_SIZE: usize = 0x8_0000; // 512 KiB batch buffer
const SCRATCH_INDIRECT_SIZE: u64 = 0x4_0000; // 256 KiB indirect payload
const SCRATCH_EVENT_OFFSET: u64 = 0x1000; // Event semaphore slots (isolated from post-sync fence_va + 0)
const MI_NOOP_DEFERRED_FILL_FLAG: u32 = 1u32 << 22; // Intel PRM MI_NOOP Identification Number Enable
const BCS_STREAM_CHUNK: usize = 64 * 1024; // 64 KiB streaming chunk (prevents host OOM on multi-GiB copies)
/// Maximum single `BCS_MEM_COPY` / `BCS_MEM_SET` 2D packet transfer size (`16 GiB`).
/// Transfers larger than this are automatically split into sequential `<= 16 GiB` packets.
pub const MAX_BCS_CHUNK: u64 = 16 * GIB;

/// Telemetry counters recorded by [`VirtualXeBackend`] during packet execution.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VirtualXeStats {
    pub h2g_messages: u64,
    pub g2h_responses: u64,
    pub batches_executed: u64,
    pub dwords_parsed: u64,
    pub ccs_walkers_executed: u64,
    pub bcs_copies_executed: u64,
    pub bcs_fills_executed: u64,
    pub pipe_controls_executed: u64,
    pub mi_flush_dw_executed: u64,
    pub semaphore_waits_executed: u64,
    pub store_data_imm_executed: u64,
    pub ppgtt_translations: u64,
    pub ppgtt_1g_pages_mapped: u64,
    pub ppgtt_2m_pages_mapped: u64,
    pub ppgtt_64k_pages_mapped: u64,
    pub ppgtt_4k_pages_mapped: u64,
    pub bytes_copied: u64,
    pub bytes_filled: u64,
}

/// Sparse 4-level (48-bit) or 5-level (57-bit) Intel Xe PPGTT page table.
#[derive(Debug, Clone)]
pub struct VirtualPpgtt {
    va_bits: u8,
    /// 1 GiB leaf PTEs keyed by `(pml5, pml4, pdp)`.
    leaves_1g: BTreeMap<(u16, u16, u16), u64>,
    /// 2 MiB leaf PTEs keyed by `(pml5, pml4, pdp, pd)`.
    leaves_2m: BTreeMap<(u16, u16, u16, u16), u64>,
    /// 64 KiB leaf PTEs keyed by `(pml5, pml4, pdp, pd, pt_64k_group)`.
    leaves_64k: BTreeMap<(u16, u16, u16, u16, u16), u64>,
    /// 4 KiB leaf PTEs keyed by `(pml5, pml4, pdp, pd, pt)`.
    leaves_4k: BTreeMap<(u16, u16, u16, u16, u16), u64>,
}

impl VirtualPpgtt {
    pub fn new(va_bits: u8) -> Self {
        Self {
            va_bits,
            leaves_1g: BTreeMap::new(),
            leaves_2m: BTreeMap::new(),
            leaves_64k: BTreeMap::new(),
            leaves_4k: BTreeMap::new(),
        }
    }

    pub fn va_bits(&self) -> u8 {
        self.va_bits
    }

    /// Maps `[va, va + size)` to `[phys_base, phys_base + size)` using the largest aligned page
    /// sizes (1 GiB -> 2 MiB -> 64 KiB -> 4 KiB) and real `xe_encode_pte` bitfields.
    pub fn map_range(
        &mut self,
        va: u64,
        phys_base: u64,
        size: u64,
        is_lmem: bool,
        pat_index: u8,
        writable: bool,
        stats: &mut VirtualXeStats,
    ) -> Result<(), ZeResult> {
        let aligned_size = align_up_u64(size, PAGE_4K)?;
        let mut off = 0u64;
        while off < aligned_size {
            let cur_va = va.checked_add(off).ok_or(ZeResult::ErrorOutOfDeviceMemory)?;
            let cur_pa = phys_base
                .checked_add(off)
                .ok_or(ZeResult::ErrorOutOfDeviceMemory)?;
            let rem = aligned_size - off;
            let idx = PpgttIndices::from_va(cur_va, self.va_bits);

            if rem >= PAGE_1G && (cur_va & (PAGE_1G - 1)) == 0 && (cur_pa & (PAGE_1G - 1)) == 0 {
                let pte = xe_encode_pte(cur_pa, is_lmem, pat_index, XE_PAGE_SHIFT_1G, writable);
                self.leaves_1g.insert((idx.pml5, idx.pml4, idx.pdp), pte);
                stats.ppgtt_1g_pages_mapped += 1;
                off += PAGE_1G;
            } else if rem >= PAGE_2M
                && (cur_va & (PAGE_2M - 1)) == 0
                && (cur_pa & (PAGE_2M - 1)) == 0
            {
                let pte = xe_encode_pte(cur_pa, is_lmem, pat_index, XE_PAGE_SHIFT_2M, writable);
                self.leaves_2m
                    .insert((idx.pml5, idx.pml4, idx.pdp, idx.pd), pte);
                stats.ppgtt_2m_pages_mapped += 1;
                off += PAGE_2M;
            } else if rem >= PAGE_64K
                && (cur_va & (PAGE_64K - 1)) == 0
                && (cur_pa & (PAGE_64K - 1)) == 0
            {
                let pte = xe_encode_pte(cur_pa, is_lmem, pat_index, XE_PAGE_SHIFT_64K, writable);
                self.leaves_64k
                    .insert((idx.pml5, idx.pml4, idx.pdp, idx.pd, idx.pt >> 4), pte);
                stats.ppgtt_64k_pages_mapped += 1;
                off += PAGE_64K;
            } else {
                let pte = xe_encode_pte(cur_pa, is_lmem, pat_index, XE_PAGE_SHIFT_4K, writable);
                self.leaves_4k
                    .insert((idx.pml5, idx.pml4, idx.pdp, idx.pd, idx.pt), pte);
                stats.ppgtt_4k_pages_mapped += 1;
                off += PAGE_4K;
            }
        }
        Ok(())
    }

    /// Unmaps `[va, va + size)` from the PPGTT.
    pub fn unmap_range(&mut self, va: u64, size: u64) {
        let Ok(aligned_size) = align_up_u64(size, PAGE_4K) else {
            return;
        };
        let mut off = 0u64;
        while off < aligned_size {
            let cur_va = va.wrapping_add(off);
            let rem = aligned_size - off;
            let idx = PpgttIndices::from_va(cur_va, self.va_bits);

            if rem >= PAGE_1G
                && (cur_va & (PAGE_1G - 1)) == 0
                && self.leaves_1g.remove(&(idx.pml5, idx.pml4, idx.pdp)).is_some()
            {
                off += PAGE_1G;
            } else if rem >= PAGE_2M
                && (cur_va & (PAGE_2M - 1)) == 0
                && self
                    .leaves_2m
                    .remove(&(idx.pml5, idx.pml4, idx.pdp, idx.pd))
                    .is_some()
            {
                off += PAGE_2M;
            } else if rem >= PAGE_64K
                && (cur_va & (PAGE_64K - 1)) == 0
                && self
                    .leaves_64k
                    .remove(&(idx.pml5, idx.pml4, idx.pdp, idx.pd, idx.pt >> 4))
                    .is_some()
            {
                off += PAGE_64K;
            } else {
                self.leaves_4k
                    .remove(&(idx.pml5, idx.pml4, idx.pdp, idx.pd, idx.pt));
                off += PAGE_4K;
            }
        }
    }

    /// Translates `va` through the PPGTT, verifying `PRESENT` and (if `require_write`) `WRITABLE`.
    pub fn translate(&self, va: u64, require_write: bool) -> Result<u64, ZeResult> {
        self.translate_span(va, require_write).map(|(pa, _)| pa)
    }

    /// Translates `va` and returns `(phys_addr, contiguous_span_bytes)` up to the leaf PTE boundary.
    pub fn translate_span(&self, va: u64, require_write: bool) -> Result<(u64, u64), ZeResult> {
        let idx = PpgttIndices::from_va(va, self.va_bits);
        if let Some(&pte) = self.leaves_1g.get(&(idx.pml5, idx.pml4, idx.pdp)) {
            let dec = xe_decode_pte(pte, XE_PAGE_SHIFT_1G);
            if !dec.present || (require_write && !dec.writable) {
                return Err(ZeResult::ErrorDeviceLost);
            }
            let page_off = va & (PAGE_1G - 1);
            return Ok((dec.phys_addr | page_off, PAGE_1G - page_off));
        }
        if let Some(&pte) = self.leaves_2m.get(&(idx.pml5, idx.pml4, idx.pdp, idx.pd)) {
            let dec = xe_decode_pte(pte, XE_PAGE_SHIFT_2M);
            if !dec.present || (require_write && !dec.writable) {
                return Err(ZeResult::ErrorDeviceLost);
            }
            let page_off = va & (PAGE_2M - 1);
            return Ok((dec.phys_addr | page_off, PAGE_2M - page_off));
        }
        if let Some(&pte) = self
            .leaves_64k
            .get(&(idx.pml5, idx.pml4, idx.pdp, idx.pd, idx.pt >> 4))
        {
            let dec = xe_decode_pte(pte, XE_PAGE_SHIFT_64K);
            if !dec.present || (require_write && !dec.writable) {
                return Err(ZeResult::ErrorDeviceLost);
            }
            let page_off = va & (PAGE_64K - 1);
            return Ok((dec.phys_addr | page_off, PAGE_64K - page_off));
        }
        if let Some(&pte) = self
            .leaves_4k
            .get(&(idx.pml5, idx.pml4, idx.pdp, idx.pd, idx.pt))
        {
            let dec = xe_decode_pte(pte, XE_PAGE_SHIFT_4K);
            if !dec.present || (require_write && !dec.writable) {
                return Err(ZeResult::ErrorDeviceLost);
            }
            let page_off = va & (PAGE_4K - 1);
            return Ok((dec.phys_addr | page_off, PAGE_4K - page_off));
        }
        Err(ZeResult::ErrorDeviceLost)
    }
}

/// Sparse on-demand 4 KiB physical page store (handles 480+ GiB address spaces cleanly).
#[derive(Debug, Clone, Default)]
pub struct SparsePhysMemory {
    pages: BTreeMap<u64, Box<[u8; 4096]>>,
}

impl SparsePhysMemory {
    pub fn read_bytes(&self, phys_addr: u64, out: &mut [u8]) {
        let mut off = 0usize;
        while off < out.len() {
            let cur_pa = phys_addr.wrapping_add(off as u64);
            let page_base = cur_pa & !(PAGE_4K - 1);
            let page_off = (cur_pa & (PAGE_4K - 1)) as usize;
            let chunk = (out.len() - off).min(4096 - page_off);
            if let Some(page) = self.pages.get(&page_base) {
                out[off..off + chunk].copy_from_slice(&page[page_off..page_off + chunk]);
            } else {
                out[off..off + chunk].fill(0);
            }
            off += chunk;
        }
    }

    pub fn write_bytes(&mut self, phys_addr: u64, data: &[u8]) {
        let mut off = 0usize;
        while off < data.len() {
            let cur_pa = phys_addr.wrapping_add(off as u64);
            let page_base = cur_pa & !(PAGE_4K - 1);
            let page_off = (cur_pa & (PAGE_4K - 1)) as usize;
            let chunk = (data.len() - off).min(4096 - page_off);
            let slice = &data[off..off + chunk];
            if slice.iter().all(|&b| b == 0) {
                if chunk == 4096 {
                    self.pages.remove(&page_base);
                } else if let Some(page) = self.pages.get_mut(&page_base) {
                    page[page_off..page_off + chunk].fill(0);
                    if page.iter().all(|&b| b == 0) {
                        self.pages.remove(&page_base);
                    }
                }
            } else {
                let page = self
                    .pages
                    .entry(page_base)
                    .or_insert_with(|| Box::new([0u8; 4096]));
                page[page_off..page_off + chunk].copy_from_slice(slice);
            }
            off += chunk;
        }
    }

    /// Sparsely zeroes `[phys_addr, phys_addr + len)` without allocating zero pages,
    /// clearing/dropping any pre-existing populated pages intersected by the range.
    pub fn clear_range(&mut self, phys_addr: u64, len: u64) {
        if len == 0 {
            return;
        }
        let end_pa = phys_addr.saturating_add(len);
        let first_page = phys_addr & !(PAGE_4K - 1);
        let last_page = end_pa.saturating_sub(1) & !(PAGE_4K - 1);
        let keys: Vec<u64> = self
            .pages
            .range(first_page..=last_page)
            .map(|(&k, _)| k)
            .collect();
        for page_base in keys {
            let page_end = page_base.saturating_add(PAGE_4K);
            let start_in_page = phys_addr.saturating_sub(page_base) as usize;
            let end_in_page = (end_pa.min(page_end) - page_base) as usize;
            if start_in_page == 0 && end_in_page == 4096 {
                self.pages.remove(&page_base);
            } else if let Some(page) = self.pages.get_mut(&page_base) {
                page[start_in_page..end_in_page].fill(0);
                if page.iter().all(|&b| b == 0) {
                    self.pages.remove(&page_base);
                }
            }
        }
    }

    /// Collects sorted, merged relative byte intervals `[start, end)` within `[0, seg_len)`
    /// where either `[src_pa, src_pa + seg_len)` or `[dst_pa, dst_pa + seg_len)` has
    /// populated 4 KiB pages.
    fn collect_active_copy_intervals(&self, src_pa: u64, dst_pa: u64, seg_len: u64) -> Vec<(u64, u64)> {
        if seg_len == 0 {
            return Vec::new();
        }
        let mut raw: Vec<(u64, u64)> = Vec::new();

        let src_end = src_pa.saturating_add(seg_len);
        let src_first = src_pa & !(PAGE_4K - 1);
        let src_last = src_end.saturating_sub(1) & !(PAGE_4K - 1);
        for (&page_pa, _) in self.pages.range(src_first..=src_last) {
            let s = page_pa.saturating_sub(src_pa);
            let e = page_pa.saturating_add(PAGE_4K).saturating_sub(src_pa).min(seg_len);
            if s < e {
                raw.push((s, e));
            }
        }

        let dst_end = dst_pa.saturating_add(seg_len);
        let dst_first = dst_pa & !(PAGE_4K - 1);
        let dst_last = dst_end.saturating_sub(1) & !(PAGE_4K - 1);
        for (&page_pa, _) in self.pages.range(dst_first..=dst_last) {
            let s = page_pa.saturating_sub(dst_pa);
            let e = page_pa.saturating_add(PAGE_4K).saturating_sub(dst_pa).min(seg_len);
            if s < e {
                raw.push((s, e));
            }
        }

        if raw.is_empty() {
            return raw;
        }
        raw.sort_unstable_by_key(|&(s, e)| (s, e));
        let mut merged: Vec<(u64, u64)> = Vec::with_capacity(raw.len());
        for (s, e) in raw {
            if let Some(last) = merged.last_mut() {
                if s <= last.1 {
                    last.1 = last.1.max(e);
                    continue;
                }
            }
            merged.push((s, e));
        }
        merged
    }

    pub fn populated_page_count(&self) -> usize {
        self.pages.len()
    }
}

/// Virtual GuC v70 CTB H2G/G2H transport & LRC registry.
#[derive(Debug, Clone, Default)]
pub struct VirtualGucCtb {
    pub h2g_log: Vec<Vec<u32>>,
    pub g2h_log: Vec<Vec<u32>>,
    pub registered_lrcs: BTreeMap<(u32, u8), u64>,
    next_fence_id: u16,
}

impl VirtualGucCtb {
    pub fn register_context(&mut self, ctx_id: u32, engine_class: u8, lrca_ggtt: u64) -> u64 {
        let desc = xe_guc_lrc_desc(lrca_ggtt, ctx_id, engine_class);
        self.registered_lrcs.insert((ctx_id, engine_class), desc);
        let fence = self.next_fence();
        let payload = [ctx_id, desc as u32, (desc >> 32) as u32];
        let mut frame = [0u32; 8];
        let n = xe_guc_ctb_encode_h2g(GUC_ACTION_H2G_REGISTER_CONTEXT, fence, &payload, &mut frame);
        self.h2g_log.push(frame[..n].to_vec());
        let mut resp = [0u32; 4];
        let m = xe_guc_ctb_encode_g2h(GUC_ACTION_H2G_REGISTER_CONTEXT, fence, &[0], &mut resp);
        self.g2h_log.push(resp[..m].to_vec());
        desc
    }

    pub fn submit_h2g_sched(&mut self, ctx_id: u32, engine_class: u8, batch_va: u64) -> Result<u16, ZeResult> {
        let desc = *self
            .registered_lrcs
            .get(&(ctx_id, engine_class))
            .ok_or(ZeResult::ErrorInvalidArgument)?;
        let fence = self.next_fence();
        let payload = [
            ctx_id,
            desc as u32,
            (desc >> 32) as u32,
            batch_va as u32,
            (batch_va >> 32) as u32,
        ];
        let mut frame = [0u32; 8];
        let n = xe_guc_ctb_encode_h2g(GUC_ACTION_H2G_SCHED_CONTEXT, fence, &payload, &mut frame);
        if n == 0 {
            return Err(ZeResult::ErrorUnknown);
        }
        // Validate roundtrip decode
        let (hdr, dec_payload) = xe_guc_ctb_decode(&frame[..n]).ok_or(ZeResult::ErrorUnknown)?;
        if hdr.action() != GUC_ACTION_H2G_SCHED_CONTEXT || dec_payload.len() != payload.len() {
            return Err(ZeResult::ErrorUnknown);
        }
        self.h2g_log.push(frame[..n].to_vec());
        Ok(fence)
    }

    pub fn emit_g2h_complete(&mut self, fence: u16) -> Result<(), ZeResult> {
        let mut resp = [0u32; 4];
        let m = xe_guc_ctb_encode_g2h(GUC_ACTION_H2G_SCHED_CONTEXT, fence, &[0], &mut resp);
        let (hdr, _) = xe_guc_ctb_decode(&resp[..m]).ok_or(ZeResult::ErrorUnknown)?;
        if !hdr.is_g2h() || hdr.fence_id() != fence {
            return Err(ZeResult::ErrorUnknown);
        }
        self.g2h_log.push(resp[..m].to_vec());
        Ok(())
    }

    fn next_fence(&mut self) -> u16 {
        self.next_fence_id = self.next_fence_id.wrapping_add(1).max(1);
        self.next_fence_id
    }
}

#[derive(Debug, Clone)]
struct VirtAlloc {
    device_idx: Option<usize>,
    mem_type: ZeMemoryType,
    size: u64,
    phys_base: u64,
}

#[derive(Debug, Clone)]
struct VirtDeviceState {
    desc: XeDeviceDescriptor,
    va_bits: u8,
    total_vram: u64,
    used_vram: u64,
    next_va: u64,
    next_pa: u64,
    scratch_batch_va: u64,
    scratch_indirect_va: u64,
    scratch_fence_va: u64,
    ppgtt: VirtualPpgtt,
    guc: VirtualGucCtb,
}

/// Virtual Intel Xe2/Xe3P hardware backend implementing [`XeBackend`].
#[derive(Debug, Clone)]
pub struct VirtualXeBackend {
    devices: Vec<VirtDeviceState>,
    host_next_va: u64,
    host_next_pa: u64,
    allocations: BTreeMap<u64, VirtAlloc>,
    phys_mem: SparsePhysMemory,
    kernel_va_table: BTreeMap<u64, String>,
    next_kernel_va: u64,
    next_token: u64,
    completed_tokens: Vec<u64>,
    stats: VirtualXeStats,
}

impl Default for VirtualXeBackend {
    /// Default 19-GPU virtual Intel fleet (indices 0..=15 preserved identically):
    /// - 0: Intel GPU D270 "Crescent Island" (Xe3P, 160 GiB LPDDR5X, 57-bit VA)
    /// - 1: Intel GPU D270 "Crescent Island" (Xe3P, 480 GiB LPDDR5X, 57-bit VA)
    /// - 2: Intel Arc Pro B70 (Xe2 Battlemage G31, 32 GiB GDDR6, 48-bit VA)
    /// - 3: Intel Arc Pro B60 (Xe2 Battlemage G21, 24 GiB GDDR6, 48-bit VA)
    /// - 4: Intel Arc B580 (Xe2 Battlemage G21, 12 GiB GDDR6, 48-bit VA)
    /// - 5: Intel Arc B570 (Xe2 Battlemage G21, 10 GiB GDDR6, 48-bit VA)
    /// - 6: Intel Data Center GPU Max 1550 (Xe-HPC, 128 GiB HBM2e, 57-bit VA)
    /// - 7: Intel Data Center GPU Max 1100 (Xe-HPC, 48 GiB HBM2e, 57-bit VA)
    /// - 8: Intel Data Center GPU Flex 170 (ATS-M, 16 GiB GDDR6, 48-bit VA)
    /// - 9: Intel Data Center GPU Flex 140 (ATS-M, 12 GiB GDDR6, 48-bit VA)
    /// - 10: Intel Arc A770 (Xe-HPG Alchemist, 16 GiB GDDR6, 48-bit VA)
    /// - 11: Intel Arc A750 (Xe-HPG Alchemist, 8 GiB GDDR6, 48-bit VA)
    /// - 12: Intel Arc Pro A60 (Xe-HPG Alchemist, 6 GiB GDDR6, 48-bit VA)
    /// - 13: Intel Arc Celestial (Xe3, 24 GiB GDDR7, 48-bit VA)
    /// - 14: Intel Data Center GPU Xe3P Server (Xe3P, 288 GiB HBM3e, 57-bit VA)
    /// - 15: Intel Data Center GPU Xe3P Pro (Xe3P, 64 GiB LPDDR5X/GDDR7, 57-bit VA)
    /// - 16: Intel Iris Xe Graphics (Xe-LP, 4 GiB LPDDR5, 48-bit VA)
    /// - 17: Intel Arc A380 (Xe-HPG Alchemist, 6 GiB GDDR6, 48-bit VA)
    /// - 18: Intel Arc A580 (Xe-HPG Alchemist, 8 GiB GDDR6, 48-bit VA)
    fn default() -> Self {
        Self::with_devices(vec![
            XeDeviceDescriptor::intel_d270_160gib(0),
            XeDeviceDescriptor::intel_d270_480gib(1),
            XeDeviceDescriptor::intel_arc_pro_b70_32gib(2),
            XeDeviceDescriptor::intel_arc_pro_b60_24gib(3),
            XeDeviceDescriptor::intel_arc_b580_12gib(4),
            XeDeviceDescriptor::intel_arc_b570_10gib(5),
            XeDeviceDescriptor::intel_max_1550_128gib(6),
            XeDeviceDescriptor::intel_max_1100_48gib(7),
            XeDeviceDescriptor::intel_flex_170_16gib(8),
            XeDeviceDescriptor::intel_flex_140_12gib(9),
            XeDeviceDescriptor::intel_arc_a770_16gib(10),
            XeDeviceDescriptor::intel_arc_a750_8gib(11),
            XeDeviceDescriptor::intel_arc_pro_a60_6gib(12),
            XeDeviceDescriptor::intel_xe3_celestial_24gib(13),
            XeDeviceDescriptor::intel_xe3p_server_288gib(14),
            XeDeviceDescriptor::intel_xe3p_pro_64gib(15),
            XeDeviceDescriptor::intel_iris_xe_4gib(16),
            XeDeviceDescriptor::intel_arc_a380_6gib(17),
            XeDeviceDescriptor::intel_arc_a580_8gib(18),
        ])
    }
}

fn is_57bit_xelink_device(device_id: u32) -> bool {
    (0x0BD0..=0x0BDF).contains(&device_id)
        || (0xD270..=0xD29F).contains(&device_id)
        || (0xE380..=0xE3FF).contains(&device_id)
}

impl VirtualXeBackend {
    pub fn with_devices(descs: Vec<XeDeviceDescriptor>) -> Self {
        let mut stats = VirtualXeStats::default();
        let mut devices = Vec::with_capacity(descs.len());

        for (i, desc) in descs.into_iter().enumerate() {
            let supports_57bit = is_57bit_xelink_device(desc.device_id)
                || desc.name.contains("Xe3P")
                || desc.name.contains("D270")
                || desc.name.contains("Xe-HPC");
            let va_bits = if supports_57bit { XE_VA_BITS_57 } else { XE_VA_BITS_48 };
            let mut ppgtt = VirtualPpgtt::new(va_bits);
            let mut guc = VirtualGucCtb::default();

            // Register CCS (ordinal 0) and BCS (ordinal 1) LRCs with GuC
            let base_lrca = ((i as u64) + 1) * 0x0010_0000;
            guc.register_context((i as u32) * 4, XE_ENGINE_CLASS_CCS, base_lrca);
            guc.register_context((i as u32) * 4 + 1, XE_ENGINE_CLASS_BCS, base_lrca + 0x10000);
            stats.h2g_messages += 2;
            stats.g2h_responses += 2;

            // Internal system aperture per device for batch buffers, indirect payloads & fences (1 MiB)
            let sys_va_base = 0x0000_0001_0000_0000u64 + (i as u64) * SCRATCH_APERTURE_SIZE;
            let sys_pa_base = 0x0000_1000_0000_0000u64 + (i as u64) * SCRATCH_APERTURE_SIZE;
            let _ = ppgtt.map_range(
                sys_va_base,
                sys_pa_base,
                SCRATCH_APERTURE_SIZE,
                true,
                3,
                true,
                &mut stats,
            );

            // User VRAM VA aperture:
            // - For 57-bit Xe3P D270: place at >= 256 TiB (1 << 48) * (i + 1) to exercise PML5!
            // - For 48-bit Xe2 Battlemage: place at 1 TiB * (i + 1) within 48-bit VA.
            let user_va_base = if va_bits >= XE_VA_BITS_57 {
                ((i as u64) + 1) * (1u64 << 48)
            } else {
                ((i as u64) + 1) * (1024 * GIB)
            };
            // Distinct physical address space per device (1 TiB stride)
            let user_pa_base = ((i as u64) + 1) * (1024 * GIB);

            devices.push(VirtDeviceState {
                total_vram: desc.vram_bytes,
                used_vram: 0,
                desc,
                va_bits,
                next_va: user_va_base,
                next_pa: user_pa_base,
                scratch_batch_va: sys_va_base,
                scratch_indirect_va: sys_va_base + (SCRATCH_BATCH_SIZE as u64),
                scratch_fence_va: sys_va_base + (SCRATCH_BATCH_SIZE as u64) + SCRATCH_INDIRECT_SIZE,
                ppgtt,
                guc,
            });
        }

        Self {
            devices,
            host_next_va: 0x0000_7000_0000_0000,
            host_next_pa: 0x0000_7000_0000_0000,
            allocations: BTreeMap::new(),
            phys_mem: SparsePhysMemory::default(),
            kernel_va_table: BTreeMap::new(),
            next_kernel_va: 0x0000_0000_8000_0000,
            next_token: 1,
            completed_tokens: Vec::new(),
            stats,
        }
    }

    pub fn stats(&self) -> &VirtualXeStats {
        &self.stats
    }

    pub fn device_va_bits(&self, device_idx: usize) -> Option<u8> {
        self.devices.get(device_idx).map(|d| d.va_bits)
    }

    pub fn device_used_bytes(&self, device_idx: usize) -> u64 {
        self.devices.get(device_idx).map_or(0, |d| d.used_vram)
    }

    pub fn device_guc(&self, device_idx: usize) -> Option<&VirtualGucCtb> {
        self.devices.get(device_idx).map(|d| &d.guc)
    }

    /// Writes bytes to a PPGTT-mapped virtual address on `device_idx` (or host VA).
    pub fn write_va(&mut self, device_idx: usize, va: u64, data: &[u8]) -> Result<(), ZeResult> {
        let mut off = 0usize;
        while off < data.len() {
            let cur_va = va.wrapping_add(off as u64);
            let page_rem = (PAGE_4K - (cur_va & (PAGE_4K - 1))) as usize;
            let chunk = (data.len() - off).min(page_rem);
            let pa = self.translate_any(device_idx, cur_va, true)?;
            self.phys_mem.write_bytes(pa, &data[off..off + chunk]);
            off += chunk;
        }
        Ok(())
    }

    /// Reads bytes from a PPGTT-mapped virtual address on `device_idx` (or host VA).
    pub fn read_va(&mut self, device_idx: usize, va: u64, out: &mut [u8]) -> Result<(), ZeResult> {
        let mut off = 0usize;
        while off < out.len() {
            let cur_va = va.wrapping_add(off as u64);
            let page_rem = (PAGE_4K - (cur_va & (PAGE_4K - 1))) as usize;
            let chunk = (out.len() - off).min(page_rem);
            let pa = self.translate_any(device_idx, cur_va, false)?;
            self.phys_mem.read_bytes(pa, &mut out[off..off + chunk]);
            off += chunk;
        }
        Ok(())
    }

    /// Executes a peer-to-peer copy from `src_dev`'s PPGTT VA to `dst_dev`'s PPGTT VA over the
    /// BCS copy engine, validating peer access and returning the negotiated Level Zero P2P flags
    /// (including `ZE_DEVICE_P2P_PROPERTY_FLAG_XELINK` on Xe3P D270 / Xe-HPC links).
    pub fn p2p_copy_between_devices(
        &mut self,
        dst_dev: usize,
        dst_va: u64,
        src_dev: usize,
        src_va: u64,
        size: u64,
    ) -> Result<u32, ZeResult> {
        if src_dev >= self.devices.len() || dst_dev >= self.devices.len() {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        if !self.can_access_peer(src_dev, dst_dev) {
            return Err(ZeResult::ErrorUnsupportedFeature);
        }
        let p2p_flags = self.p2p_properties(src_dev, dst_dev);
        if (p2p_flags & ZE_DEVICE_P2P_PROPERTY_FLAG_ACCESS) == 0 {
            return Err(ZeResult::ErrorUnsupportedFeature);
        }
        if size == 0 {
            return Ok(p2p_flags);
        }
        if src_va.checked_add(size).is_none() || dst_va.checked_add(size).is_none() {
            return Err(ZeResult::ErrorInvalidSize);
        }
        // Validate every page in both source and destination device PPGTTs before submitting BCS.
        let mut off = 0u64;
        while off < size {
            let (_, s_rem) = self.devices[src_dev]
                .ppgtt
                .translate_span(src_va + off, false)?;
            let (_, d_rem) = self.devices[dst_dev]
                .ppgtt
                .translate_span(dst_va + off, true)?;
            off += (size - off).min(s_rem).min(d_rem).max(1);
        }
        let cmd = RecordedCommand::MemoryCopy {
            dst: dst_va,
            src: src_va,
            size,
            signal_event: None,
            wait_events: Vec::new(),
        };
        let _ = self.submit_commands(dst_dev, 1, &[cmd])?;
        crate::prof::record_p2p_copy();
        Ok(p2p_flags)
    }

    /// Replays a recorded command list `iterations` times on `device_idx` / `queue_ordinal`,
    /// returning the per-iteration completion tokens.
    pub fn replay_command_list(
        &mut self,
        device_idx: usize,
        queue_ordinal: u32,
        commands: &[RecordedCommand],
        iterations: u32,
    ) -> Result<Vec<u64>, ZeResult> {
        if device_idx >= self.devices.len() || iterations == 0 {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        let mut tokens = Vec::with_capacity(iterations as usize);
        for _ in 0..iterations {
            let tok = self.submit_commands(device_idx, queue_ordinal, commands)?;
            tokens.push(tok);
        }
        Ok(tokens)
    }

    fn translate_any(
        &mut self,
        device_idx: usize,
        va: u64,
        require_write: bool,
    ) -> Result<u64, ZeResult> {
        self.translate_any_span(device_idx, va, require_write)
            .map(|(pa, _)| pa)
    }

    fn translate_any_span(
        &mut self,
        device_idx: usize,
        va: u64,
        require_write: bool,
    ) -> Result<(u64, u64), ZeResult> {
        self.stats.ppgtt_translations += 1;
        if let Some(dev) = self.devices.get(device_idx) {
            if let Ok(span) = dev.ppgtt.translate_span(va, require_write) {
                return Ok(span);
            }
        }
        // Check peer devices (for P2P copies) and host allocations
        for (idx, dev) in self.devices.iter().enumerate() {
            if idx != device_idx {
                if let Ok(span) = dev.ppgtt.translate_span(va, require_write) {
                    return Ok(span);
                }
            }
        }
        // Host USM allocation
        if let Some((&base, alloc)) = self.allocations.range(..=va).next_back() {
            if alloc.device_idx.is_none() {
                let rel = va.wrapping_sub(base);
                if rel < alloc.size {
                    return Ok((alloc.phys_base.wrapping_add(rel), alloc.size - rel));
                }
            }
        }
        Err(ZeResult::ErrorDeviceLost)
    }

    fn kernel_va_for(&mut self, name: &str) -> u64 {
        for (&va, kname) in &self.kernel_va_table {
            if kname == name {
                return va;
            }
        }
        let va = self.next_kernel_va;
        self.next_kernel_va += 4096;
        self.kernel_va_table.insert(va, name.to_string());
        va
    }

    fn execute_virtual_kernel(
        &mut self,
        device_idx: usize,
        kernel_va: u64,
        indirect_va: u64,
        indirect_len: u32,
        group_count: [u32; 3],
        local_size: [u32; 3],
    ) -> Result<(), ZeResult> {
        let Some(name) = self.kernel_va_table.get(&kernel_va).cloned() else {
            return Ok(());
        };
        let mut payload = vec![0u8; indirect_len as usize];
        if indirect_len > 0 {
            self.read_va(device_idx, indirect_va, &mut payload)?;
        }

        match name.as_str() {
            // Standard gpu-compute-lab LCG step kernel:
            // arg0 (off 0, 8B): data_va: u64
            // arg1 (off 8, 4B): len_words: u32
            // arg2 (off 12, 4B): steps: u32
            "gcl_step" => {
                if payload.len() < 16 {
                    return Err(ZeResult::ErrorInvalidArgument);
                }
                let data_va = u64::from_le_bytes(payload[0..8].try_into().unwrap());
                let len_words = u32::from_le_bytes(payload[8..12].try_into().unwrap()) as usize;
                let steps = u32::from_le_bytes(payload[12..16].try_into().unwrap());
                let total_threads = (group_count[0] as usize)
                    .saturating_mul(local_size[0].max(1) as usize);
                let active = len_words.min(total_threads);
                let mut raw = vec![0u8; active * 4];
                self.read_va(device_idx, data_va, &mut raw)?;
                for i in 0..active {
                    let mut x = u32::from_le_bytes(raw[i * 4..i * 4 + 4].try_into().unwrap());
                    for _ in 0..steps {
                        x = x.wrapping_mul(1664525).wrapping_add(1013904223) ^ (i as u32);
                    }
                    raw[i * 4..i * 4 + 4].copy_from_slice(&x.to_le_bytes());
                }
                self.write_va(device_idx, data_va, &raw)?;
            }
            // Vector add kernel:
            // arg0 (off 0, 8B): dst_va, arg1 (off 8, 8B): a_va, arg2 (off 16, 8B): b_va, arg3 (off 24, 4B): len
            "vec_add_u32" => {
                if payload.len() < 28 {
                    return Err(ZeResult::ErrorInvalidArgument);
                }
                let dst_va = u64::from_le_bytes(payload[0..8].try_into().unwrap());
                let a_va = u64::from_le_bytes(payload[8..16].try_into().unwrap());
                let b_va = u64::from_le_bytes(payload[16..24].try_into().unwrap());
                let len = u32::from_le_bytes(payload[24..28].try_into().unwrap()) as usize;
                let total_threads = (group_count[0] as usize)
                    .saturating_mul(local_size[0].max(1) as usize);
                let active = len.min(total_threads);
                let mut a_raw = vec![0u8; active * 4];
                let mut b_raw = vec![0u8; active * 4];
                let mut out_raw = vec![0u8; active * 4];
                self.read_va(device_idx, a_va, &mut a_raw)?;
                self.read_va(device_idx, b_va, &mut b_raw)?;
                for i in 0..active {
                    let av = u32::from_le_bytes(a_raw[i * 4..i * 4 + 4].try_into().unwrap());
                    let bv = u32::from_le_bytes(b_raw[i * 4..i * 4 + 4].try_into().unwrap());
                    out_raw[i * 4..i * 4 + 4].copy_from_slice(&av.wrapping_add(bv).to_le_bytes());
                }
                self.write_va(device_idx, dst_va, &out_raw)?;
            }
            crate::compute_algos::KERNEL_GEMM_F16_BF16_F32 => {
                if payload.len() < 44 {
                    return Err(ZeResult::ErrorInvalidArgument);
                }
                let c_va = u64::from_le_bytes(payload[0..8].try_into().unwrap());
                let a_va = u64::from_le_bytes(payload[8..16].try_into().unwrap());
                let b_va = u64::from_le_bytes(payload[16..24].try_into().unwrap());
                let m = u32::from_le_bytes(payload[24..28].try_into().unwrap()) as usize;
                let n = u32::from_le_bytes(payload[28..32].try_into().unwrap()) as usize;
                let k = u32::from_le_bytes(payload[32..36].try_into().unwrap()) as usize;
                let mode = u32::from_le_bytes(payload[36..40].try_into().unwrap());
                let tile = u32::from_le_bytes(payload[40..44].try_into().unwrap()) as usize;
                let mut a_raw = vec![0u8; m * k * 2];
                let mut b_raw = vec![0u8; k * n * 2];
                self.read_va(device_idx, a_va, &mut a_raw)?;
                self.read_va(device_idx, b_va, &mut b_raw)?;
                let a: Vec<u16> = a_raw
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                let b: Vec<u16> = b_raw
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                let c = crate::compute_algos::tiled_gemm_f16_bf16_f32(&a, &b, m, n, k, mode, if tile == 0 { 16 } else { tile });
                let mut c_raw = Vec::with_capacity(c.len() * 4);
                for v in c {
                    c_raw.extend_from_slice(&v.to_le_bytes());
                }
                self.write_va(device_idx, c_va, &c_raw)?;
            }
            crate::compute_algos::KERNEL_BLELLOCH_SCAN_U32 => {
                if payload.len() < 24 {
                    return Err(ZeResult::ErrorInvalidArgument);
                }
                let out_va = u64::from_le_bytes(payload[0..8].try_into().unwrap());
                let in_va = u64::from_le_bytes(payload[8..16].try_into().unwrap());
                let n = u32::from_le_bytes(payload[16..20].try_into().unwrap()) as usize;
                let inclusive = u32::from_le_bytes(payload[20..24].try_into().unwrap()) != 0;
                let mut in_raw = vec![0u8; n * 4];
                self.read_va(device_idx, in_va, &mut in_raw)?;
                let inp: Vec<u32> = in_raw
                    .chunks_exact(4)
                    .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
                    .collect();
                let out = crate::compute_algos::blelloch_scan_u32(&inp, inclusive);
                let mut out_raw = Vec::with_capacity(out.len() * 4);
                for v in out {
                    out_raw.extend_from_slice(&v.to_le_bytes());
                }
                self.write_va(device_idx, out_va, &out_raw)?;
            }
            crate::compute_algos::KERNEL_RADIX_SORT_PASS_U32 => {
                if payload.len() < 24 {
                    return Err(ZeResult::ErrorInvalidArgument);
                }
                let out_va = u64::from_le_bytes(payload[0..8].try_into().unwrap());
                let in_va = u64::from_le_bytes(payload[8..16].try_into().unwrap());
                let n = u32::from_le_bytes(payload[16..20].try_into().unwrap()) as usize;
                let shift = u32::from_le_bytes(payload[20..24].try_into().unwrap());
                let mut in_raw = vec![0u8; n * 4];
                self.read_va(device_idx, in_va, &mut in_raw)?;
                let inp: Vec<u32> = in_raw
                    .chunks_exact(4)
                    .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
                    .collect();
                let out = crate::compute_algos::radix_sort_pass_u32(&inp, shift);
                let mut out_raw = Vec::with_capacity(out.len() * 4);
                for v in out {
                    out_raw.extend_from_slice(&v.to_le_bytes());
                }
                self.write_va(device_idx, out_va, &out_raw)?;
            }
            crate::compute_algos::KERNEL_FLASH_ATTENTION_TILE_F32 => {
                if payload.len() < 56 {
                    return Err(ZeResult::ErrorInvalidArgument);
                }
                let o_va = u64::from_le_bytes(payload[0..8].try_into().unwrap());
                let q_va = u64::from_le_bytes(payload[8..16].try_into().unwrap());
                let k_va = u64::from_le_bytes(payload[16..24].try_into().unwrap());
                let v_va = u64::from_le_bytes(payload[24..32].try_into().unwrap());
                let seq_q = u32::from_le_bytes(payload[32..36].try_into().unwrap()) as usize;
                let seq_kv = u32::from_le_bytes(payload[36..40].try_into().unwrap()) as usize;
                let head_dim = u32::from_le_bytes(payload[40..44].try_into().unwrap()) as usize;
                let scale = f32::from_bits(u32::from_le_bytes(payload[44..48].try_into().unwrap()));
                let tile_kv = u32::from_le_bytes(payload[48..52].try_into().unwrap()) as usize;
                let causal = u32::from_le_bytes(payload[52..56].try_into().unwrap()) != 0;
                let mut q_raw = vec![0u8; seq_q * head_dim * 4];
                let mut k_raw = vec![0u8; seq_kv * head_dim * 4];
                let mut v_raw = vec![0u8; seq_kv * head_dim * 4];
                self.read_va(device_idx, q_va, &mut q_raw)?;
                self.read_va(device_idx, k_va, &mut k_raw)?;
                self.read_va(device_idx, v_va, &mut v_raw)?;
                let to_f32 = |buf: &[u8]| -> Vec<f32> {
                    buf.chunks_exact(4)
                        .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
                        .collect()
                };
                let o = crate::compute_algos::flash_attention_tile_f32(
                    &to_f32(&q_raw),
                    &to_f32(&k_raw),
                    &to_f32(&v_raw),
                    seq_q,
                    seq_kv,
                    head_dim,
                    scale,
                    if tile_kv == 0 { 16 } else { tile_kv },
                    causal,
                );
                let mut o_raw = Vec::with_capacity(o.len() * 4);
                for v in o {
                    o_raw.extend_from_slice(&v.to_le_bytes());
                }
                self.write_va(device_idx, o_va, &o_raw)?;
            }
            crate::compute_algos::KERNEL_SHA256_BLOCKS => {
                if payload.len() < 24 {
                    return Err(ZeResult::ErrorInvalidArgument);
                }
                let out_va = u64::from_le_bytes(payload[0..8].try_into().unwrap());
                let in_va = u64::from_le_bytes(payload[8..16].try_into().unwrap());
                let n_blocks = u32::from_le_bytes(payload[16..20].try_into().unwrap()) as usize;
                let mut in_raw = vec![0u8; n_blocks * 64];
                self.read_va(device_idx, in_va, &mut in_raw)?;
                let out = crate::compute_algos::sha256_blocks(&in_raw, n_blocks);
                self.write_va(device_idx, out_va, &out)?;
            }
            _ => {
                // Unknown/custom ZEBin kernels still validate indirect payload fetch & walker fields
            }
        }
        Ok(())
    }

    fn stream_copy_va(
        &mut self,
        device_idx: usize,
        dst_va: u64,
        src_va: u64,
        total: u64,
    ) -> Result<(), ZeResult> {
        if total == 0 || dst_va == src_va {
            return Ok(());
        }
        let overlap_upward = dst_va > src_va && dst_va < src_va.saturating_add(total);

        // Validate leaf PTE spans across [src_va, src_va + total) and [dst_va, dst_va + total)
        // in O(num_leaf_ptes) rather than O(total / 4096).
        let mut segments: Vec<(u64, u64, u64)> = Vec::new();
        let mut off = 0u64;
        while off < total {
            let (src_pa, src_span) =
                self.translate_any_span(device_idx, src_va.wrapping_add(off), false)?;
            let (dst_pa, dst_span) =
                self.translate_any_span(device_idx, dst_va.wrapping_add(off), true)?;
            let seg_len = (total - off).min(src_span).min(dst_span);
            segments.push((src_pa, dst_pa, seg_len));
            off += seg_len;
        }

        let mut buf = vec![0u8; BCS_STREAM_CHUNK];
        let seg_indices: Box<dyn Iterator<Item = usize>> = if overlap_upward {
            Box::new((0..segments.len()).rev())
        } else {
            Box::new(0..segments.len())
        };

        for seg_idx in seg_indices {
            let (src_pa, dst_pa, seg_len) = segments[seg_idx];
            let intervals = self
                .phys_mem
                .collect_active_copy_intervals(src_pa, dst_pa, seg_len);
            if intervals.is_empty() {
                continue;
            }
            if overlap_upward {
                for &(s, e) in intervals.iter().rev() {
                    let mut rem = e - s;
                    while rem > 0 {
                        let chunk = (rem as usize).min(buf.len());
                        rem -= chunk as u64;
                        let cur_off = s + rem;
                        self.phys_mem
                            .read_bytes(src_pa.wrapping_add(cur_off), &mut buf[..chunk]);
                        self.phys_mem
                            .write_bytes(dst_pa.wrapping_add(cur_off), &buf[..chunk]);
                    }
                }
            } else {
                for &(s, e) in &intervals {
                    let mut cur_off = s;
                    while cur_off < e {
                        let chunk = ((e - cur_off) as usize).min(buf.len());
                        self.phys_mem
                            .read_bytes(src_pa.wrapping_add(cur_off), &mut buf[..chunk]);
                        self.phys_mem
                            .write_bytes(dst_pa.wrapping_add(cur_off), &buf[..chunk]);
                        cur_off += chunk as u64;
                    }
                }
            }
        }
        Ok(())
    }

    fn stream_fill_va(
        &mut self,
        device_idx: usize,
        dst_va: u64,
        total: u64,
        pattern: &[u8],
    ) -> Result<(), ZeResult> {
        if total == 0 || pattern.is_empty() {
            return Ok(());
        }
        // Validate leaf PTE spans across [dst_va, dst_va + total) once.
        let mut segments: Vec<(u64, u64, u64)> = Vec::new();
        let mut off = 0u64;
        while off < total {
            let (dst_pa, dst_span) =
                self.translate_any_span(device_idx, dst_va.wrapping_add(off), true)?;
            let seg_len = (total - off).min(dst_span);
            segments.push((off, dst_pa, seg_len));
            off += seg_len;
        }

        if pattern.iter().all(|&b| b == 0) {
            for (_, dst_pa, seg_len) in segments {
                self.phys_mem.clear_range(dst_pa, seg_len);
            }
            return Ok(());
        }

        let chunk_cap = (total as usize).min(BCS_STREAM_CHUNK);
        let mut buf = vec![0u8; chunk_cap];
        if pattern.len() == 1 {
            buf.fill(pattern[0]);
            for (_, dst_pa, seg_len) in segments {
                let mut seg_off = 0u64;
                while seg_off < seg_len {
                    let chunk = ((seg_len - seg_off) as usize).min(chunk_cap);
                    self.phys_mem
                        .write_bytes(dst_pa.wrapping_add(seg_off), &buf[..chunk]);
                    seg_off += chunk as u64;
                }
            }
        } else {
            let plen = pattern.len();
            for (va_base_off, dst_pa, seg_len) in segments {
                let mut seg_off = 0u64;
                while seg_off < seg_len {
                    let chunk = ((seg_len - seg_off) as usize).min(chunk_cap);
                    let base_mod = ((va_base_off + seg_off) as usize) % plen;
                    for (i, b) in buf[..chunk].iter_mut().enumerate() {
                        *b = pattern[(base_mod + i) % plen];
                    }
                    self.phys_mem
                        .write_bytes(dst_pa.wrapping_add(seg_off), &buf[..chunk]);
                    seg_off += chunk as u64;
                }
            }
        }
        Ok(())
    }

    /// Virtual Command Streamer: fetches, decodes, and executes real Intel Xe DWORD packets.
    fn execute_batch_dwords(
        &mut self,
        device_idx: usize,
        batch_va: u64,
        dw_count: usize,
        deferred_fills: &[(u64, u64, Vec<u8>)],
    ) -> Result<(), ZeResult> {
        let mut raw = vec![0u8; dw_count * 4];
        self.read_va(device_idx, batch_va, &mut raw)?;
        let dwords: Vec<u32> = raw
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
            .collect();

        let mut pc = 0usize;
        while pc < dwords.len() {
            let hdr = dwords[pc];
            if hdr == XE_CMD_MI_NOOP {
                pc += 1;
                self.stats.dwords_parsed += 1;
                continue;
            }
            if (hdr & 0xffc0_0000) == MI_NOOP_DEFERRED_FILL_FLAG {
                let idx = (hdr & 0x003f_ffff) as usize;
                let (dst_va, size, ref pattern) = *deferred_fills
                    .get(idx)
                    .ok_or(ZeResult::ErrorUnknown)?;
                self.stream_fill_va(device_idx, dst_va, size, pattern)?;
                self.stats.bcs_fills_executed += 1;
                self.stats.bytes_filled += size;
                self.stats.dwords_parsed += 1;
                pc += 1;
                continue;
            }
            if hdr == XE_CMD_MI_BATCH_BUFFER_END {
                self.stats.dwords_parsed += 1;
                break;
            }
            if hdr == XE_CMD_COMPUTE_WALKER_HDR {
                if pc + COMPUTE_WALKER_DWORDS > dwords.len() {
                    return Err(ZeResult::ErrorUnknown);
                }
                let w = &dwords[pc..pc + COMPUTE_WALKER_DWORDS];
                let indirect_len = w[1] & 0x0001_ffff;
                let indirect_va = (w[2] as u64) | ((w[3] as u64) << 32);
                let local_size = [w[6], w[7], w[8]];
                let group_count = [w[9], w[10], w[11]];
                let kernel_va = (w[18] as u64) | ((w[19] as u64) << 32);
                self.execute_virtual_kernel(
                    device_idx,
                    kernel_va,
                    indirect_va,
                    indirect_len,
                    group_count,
                    local_size,
                )?;
                // Post-sync immediate write (DW26..DW30)
                if w[26] == 1 {
                    let ps_va = (w[27] as u64) | ((w[28] as u64) << 32);
                    let ps_val = (w[29] as u64) | ((w[30] as u64) << 32);
                    if ps_va != 0 {
                        self.write_va(device_idx, ps_va, &ps_val.to_le_bytes())?;
                    }
                }
                self.stats.ccs_walkers_executed += 1;
                crate::prof::record_dispatch();
                self.stats.dwords_parsed += COMPUTE_WALKER_DWORDS as u64;
                pc += COMPUTE_WALKER_DWORDS;
                continue;
            }
            if (hdr & !(1u32 << 17)) == XE_CMD_BCS_MEM_COPY_HDR {
                if pc + BCS_MEM_COPY_DWORDS > dwords.len() {
                    return Err(ZeResult::ErrorUnknown);
                }
                let p = &dwords[pc..pc + BCS_MEM_COPY_DWORDS];
                let width = (p[1] as u64) + 1;
                let height = (p[2] as u64) + 1;
                let src_va = (p[5] as u64) | ((p[6] as u64) << 32);
                let dst_va = (p[7] as u64) | ((p[8] as u64) << 32);
                let total = width * height;
                self.stream_copy_va(device_idx, dst_va, src_va, total)?;
                self.stats.bcs_copies_executed += 1;
                crate::prof::record_copy();
                self.stats.bytes_copied += total;
                self.stats.dwords_parsed += BCS_MEM_COPY_DWORDS as u64;
                pc += BCS_MEM_COPY_DWORDS;
                continue;
            }
            if (hdr & !(1u32 << 17)) == XE_CMD_BCS_MEM_SET_HDR {
                if pc + BCS_MEM_SET_DWORDS > dwords.len() {
                    return Err(ZeResult::ErrorUnknown);
                }
                let p = &dwords[pc..pc + BCS_MEM_SET_DWORDS];
                let width = (p[1] as u64) + 1;
                let height = (p[2] as u64) + 1;
                let dst_va = (p[4] as u64) | ((p[5] as u64) << 32);
                let fill_byte = (p[6] & 0xff) as u8;
                let total = width * height;
                self.stream_fill_va(device_idx, dst_va, total, &[fill_byte])?;
                self.stats.bcs_fills_executed += 1;
                self.stats.bytes_filled += total;
                self.stats.dwords_parsed += BCS_MEM_SET_DWORDS as u64;
                pc += BCS_MEM_SET_DWORDS;
                continue;
            }
            if hdr == XE_CMD_PIPE_CONTROL_HDR {
                if pc + PIPE_CONTROL_DWORDS > dwords.len() {
                    return Err(ZeResult::ErrorUnknown);
                }
                let p = &dwords[pc..pc + PIPE_CONTROL_DWORDS];
                if (p[1] & (1u32 << 14)) != 0 {
                    let va = (p[2] as u64) | ((p[3] as u64) << 32);
                    let val = (p[4] as u64) | ((p[5] as u64) << 32);
                    if va != 0 {
                        self.write_va(device_idx, va, &val.to_le_bytes())?;
                    }
                }
                self.stats.pipe_controls_executed += 1;
                self.stats.dwords_parsed += PIPE_CONTROL_DWORDS as u64;
                pc += PIPE_CONTROL_DWORDS;
                continue;
            }
            if (hdr & 0xff80_00ff) == XE_CMD_MI_FLUSH_DW_HDR {
                if pc + MI_FLUSH_DW_DWORDS > dwords.len() {
                    return Err(ZeResult::ErrorUnknown);
                }
                let p = &dwords[pc..pc + MI_FLUSH_DW_DWORDS];
                if (p[0] & (1u32 << 14)) != 0 {
                    let va = (p[1] as u64) | ((p[2] as u64) << 32);
                    let val = (p[3] as u64) | ((p[4] as u64) << 32);
                    if va != 0 {
                        self.write_va(device_idx, va, &val.to_le_bytes())?;
                    }
                }
                self.stats.mi_flush_dw_executed += 1;
                self.stats.dwords_parsed += MI_FLUSH_DW_DWORDS as u64;
                pc += MI_FLUSH_DW_DWORDS;
                continue;
            }
            if (hdr & (0x3f << 23)) == XE_CMD_MI_SEMAPHORE_WAIT_OP {
                if pc + MI_SEMAPHORE_WAIT_DWORDS > dwords.len() {
                    return Err(ZeResult::ErrorUnknown);
                }
                self.stats.semaphore_waits_executed += 1;
                self.stats.dwords_parsed += MI_SEMAPHORE_WAIT_DWORDS as u64;
                pc += MI_SEMAPHORE_WAIT_DWORDS;
                continue;
            }
            if hdr == XE_CMD_MI_STORE_DATA_IMM_HDR {
                if pc + MI_STORE_DATA_IMM_DWORDS > dwords.len() {
                    return Err(ZeResult::ErrorUnknown);
                }
                let p = &dwords[pc..pc + MI_STORE_DATA_IMM_DWORDS];
                let va = (p[1] as u64) | ((p[2] as u64) << 32);
                let val = (p[3] as u64) | ((p[4] as u64) << 32);
                if va != 0 {
                    self.write_va(device_idx, va, &val.to_le_bytes())?;
                }
                self.stats.store_data_imm_executed += 1;
                self.stats.dwords_parsed += MI_STORE_DATA_IMM_DWORDS as u64;
                pc += MI_STORE_DATA_IMM_DWORDS;
                continue;
            }
            if (hdr & (0x3f << 23)) == XE_CMD_MI_BATCH_BUFFER_START_OP {
                pc += 3;
                self.stats.dwords_parsed += 3;
                continue;
            }
            return Err(ZeResult::ErrorUnknown);
        }
        self.stats.batches_executed += 1;
        Ok(())
    }
}

fn align_up_u64(val: u64, align: u64) -> Result<u64, ZeResult> {
    let eff = if align == 0 { PAGE_4K } else { align };
    if !eff.is_power_of_two() {
        return Err(ZeResult::ErrorUnsupportedAlignment);
    }
    let mask = eff - 1;
    val.checked_add(mask)
        .map(|v| v & !mask)
        .ok_or(ZeResult::ErrorOutOfDeviceMemory)
}

impl XeBackend for VirtualXeBackend {
    fn enumerate_devices(&self) -> Vec<XeDeviceDescriptor> {
        self.devices.iter().map(|d| d.desc.clone()).collect()
    }

    fn alloc_device(&mut self, device_idx: usize, size: u64, align: u64) -> Result<u64, ZeResult> {
        if size == 0 {
            return Err(ZeResult::ErrorInvalidSize);
        }
        let dev = self
            .devices
            .get_mut(device_idx)
            .ok_or(ZeResult::ErrorInvalidArgument)?;
        let new_used = dev
            .used_vram
            .checked_add(size)
            .ok_or(ZeResult::ErrorOutOfDeviceMemory)?;
        if new_used > dev.total_vram {
            return Err(ZeResult::ErrorOutOfDeviceMemory);
        }

        let eff_align = align.max(PAGE_4K);
        let aligned_va = align_up_u64(dev.next_va, eff_align)?;
        let aligned_pa = align_up_u64(dev.next_pa, eff_align)?;
        let map_size = align_up_u64(size, PAGE_4K)?;
        let next_va = aligned_va
            .checked_add(map_size)
            .ok_or(ZeResult::ErrorOutOfDeviceMemory)?;
        let next_pa = aligned_pa
            .checked_add(map_size)
            .ok_or(ZeResult::ErrorOutOfDeviceMemory)?;

        dev.ppgtt
            .map_range(aligned_va, aligned_pa, map_size, true, 3, true, &mut self.stats)?;
        dev.used_vram = new_used;
        dev.next_va = next_va;
        dev.next_pa = next_pa;

        self.allocations.insert(
            aligned_va,
            VirtAlloc {
                device_idx: Some(device_idx),
                mem_type: ZeMemoryType::Device,
                size,
                phys_base: aligned_pa,
            },
        );
        Ok(aligned_va)
    }

    fn alloc_host(&mut self, size: u64, align: u64) -> Result<u64, ZeResult> {
        if size == 0 {
            return Err(ZeResult::ErrorInvalidSize);
        }
        let eff_align = align.max(PAGE_4K);
        let aligned_va = align_up_u64(self.host_next_va, eff_align)?;
        let aligned_pa = align_up_u64(self.host_next_pa, eff_align)?;
        let map_size = align_up_u64(size, PAGE_4K)?;
        self.host_next_va = aligned_va
            .checked_add(map_size)
            .ok_or(ZeResult::ErrorOutOfHostMemory)?;
        self.host_next_pa = aligned_pa
            .checked_add(map_size)
            .ok_or(ZeResult::ErrorOutOfHostMemory)?;

        self.allocations.insert(
            aligned_va,
            VirtAlloc {
                device_idx: None,
                mem_type: ZeMemoryType::Host,
                size,
                phys_base: aligned_pa,
            },
        );
        Ok(aligned_va)
    }

    fn alloc_shared(&mut self, device_idx: usize, size: u64, align: u64) -> Result<u64, ZeResult> {
        let ptr = self.alloc_device(device_idx, size, align)?;
        if let Some(a) = self.allocations.get_mut(&ptr) {
            a.mem_type = ZeMemoryType::Shared;
        }
        Ok(ptr)
    }

    fn query_alloc(&self, ptr: u64) -> Option<(ZeMemoryType, Option<usize>, u64)> {
        let (&base, alloc) = self.allocations.range(..=ptr).next_back()?;
        let rel = ptr.checked_sub(base)?;
        if rel < alloc.size {
            let page_size = if alloc.size >= PAGE_1G {
                PAGE_1G
            } else if alloc.size >= PAGE_2M {
                PAGE_2M
            } else if alloc.size >= PAGE_64K {
                PAGE_64K
            } else {
                PAGE_4K
            };
            Some((alloc.mem_type, alloc.device_idx, page_size))
        } else {
            None
        }
    }

    fn can_access_peer(&self, device_a: usize, device_b: usize) -> bool {
        device_a < self.devices.len() && device_b < self.devices.len()
    }

    fn p2p_properties(&self, device_a: usize, device_b: usize) -> u32 {
        let (Some(a), Some(b)) = (self.devices.get(device_a), self.devices.get(device_b)) else {
            return 0;
        };
        let xelink_a = is_57bit_xelink_device(a.desc.device_id);
        let xelink_b = is_57bit_xelink_device(b.desc.device_id);
        if device_a == device_b {
            let mut flags = ZE_DEVICE_P2P_PROPERTY_FLAG_ACCESS | ZE_DEVICE_P2P_PROPERTY_FLAG_ATOMICS;
            if xelink_a {
                flags |= ZE_DEVICE_P2P_PROPERTY_FLAG_XELINK;
            }
            return flags;
        }
        let same_hpc = (0x0BD0..=0x0BDF).contains(&a.desc.device_id)
            && (0x0BD0..=0x0BDF).contains(&b.desc.device_id);
        let same_xe3p = ((0xD270..=0xD29F).contains(&a.desc.device_id)
            || (0xE380..=0xE3FF).contains(&a.desc.device_id))
            && ((0xD270..=0xD29F).contains(&b.desc.device_id)
                || (0xE380..=0xE3FF).contains(&b.desc.device_id));
        if (same_hpc || same_xe3p) && xelink_a && xelink_b {
            ZE_DEVICE_P2P_PROPERTY_FLAG_ACCESS
                | ZE_DEVICE_P2P_PROPERTY_FLAG_ATOMICS
                | ZE_DEVICE_P2P_PROPERTY_FLAG_XELINK
        } else {
            ZE_DEVICE_P2P_PROPERTY_FLAG_ACCESS
        }
    }

    fn free_mem(&mut self, ptr: u64) -> Result<(), ZeResult> {
        let alloc = self
            .allocations
            .remove(&ptr)
            .ok_or(ZeResult::ErrorInvalidArgument)?;
        if let Some(dev_idx) = alloc.device_idx {
            if let Some(dev) = self.devices.get_mut(dev_idx) {
                dev.ppgtt.unmap_range(ptr, alloc.size);
                dev.used_vram = dev.used_vram.saturating_sub(alloc.size);
            }
        }
        Ok(())
    }

    fn submit_commands(
        &mut self,
        device_idx: usize,
        queue_ordinal: u32,
        commands: &[RecordedCommand],
    ) -> Result<u64, ZeResult> {
        if device_idx >= self.devices.len() {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        let token = self.next_token;
        self.next_token += 1;

        let (batch_va, indirect_base_va, fence_va) = {
            let dev = &self.devices[device_idx];
            (dev.scratch_batch_va, dev.scratch_indirect_va, dev.scratch_fence_va)
        };

        let mut dwords: Vec<u32> = Vec::with_capacity(256);
        let mut deferred_fills: Vec<(u64, u64, Vec<u8>)> = Vec::new();
        let mut indirect_off = 0u64;
        let mut has_compute = false;
        let event_base_va = fence_va + SCRATCH_EVENT_OFFSET;

        for cmd in commands {
            match cmd {
                RecordedCommand::LaunchKernel {
                    kernel_name,
                    group_size,
                    group_count,
                    simd_size,
                    slm_size,
                    payload,
                    wait_events,
                    ..
                } => {
                    has_compute = true;
                    for ev in wait_events {
                        let mut tmp = [0u32; MI_SEMAPHORE_WAIT_DWORDS];
                        let n = xe_emit_mi_semaphore_wait(
                            &mut tmp,
                            event_base_va + (ev.raw() & 0xff) * 8,
                            1,
                            MI_SEMAPHORE_SAD_GTE,
                        );
                        dwords.extend_from_slice(&tmp[..n]);
                    }

                    let ind_va = indirect_base_va + indirect_off;
                    if !payload.is_empty() {
                        let aligned_len = align_up_u64(payload.len() as u64, 64)?;
                        if indirect_off.saturating_add(aligned_len) > SCRATCH_INDIRECT_SIZE {
                            return Err(ZeResult::ErrorOutOfDeviceMemory);
                        }
                        self.write_va(device_idx, ind_va, payload)?;
                        indirect_off += aligned_len;
                    }
                    let kernel_va = self.kernel_va_for(kernel_name);
                    let spec = XeComputeWalkerSpec {
                        kernel_start_va: kernel_va,
                        indirect_data_va: if payload.is_empty() { 0 } else { ind_va },
                        post_sync_va: 0,
                        post_sync_imm: 0,
                        inline_data: [0u32; 8],
                        group_count: [
                            group_count.group_count_x,
                            group_count.group_count_y,
                            group_count.group_count_z,
                        ],
                        local_size: *group_size,
                        indirect_data_len: payload.len() as u32,
                        simd_size: (*simd_size as u8).max(16),
                        slm_size_kb: (*slm_size / 1024) as u8,
                        barrier_count: 0,
                        use_inline_data: 0,
                    };
                    let mut tmp = [0u32; COMPUTE_WALKER_DWORDS];
                    let n = xe_emit_compute_walker(&mut tmp, &spec);
                    dwords.extend_from_slice(&tmp[..n]);

                    let mut pc = [0u32; PIPE_CONTROL_DWORDS];
                    let m = xe_emit_pipe_control(&mut pc, 0, 0, true, true);
                    dwords.extend_from_slice(&pc[..m]);
                }
                RecordedCommand::MemoryCopy { dst, src, size, .. } => {
                    if *size > 0 {
                        let overlap_upward = *dst > *src && *dst < src.saturating_add(*size);
                        if overlap_upward {
                            let mut rem = *size;
                            while rem > 0 {
                                let chunk = rem.min(MAX_BCS_CHUNK);
                                rem -= chunk;
                                let mut tmp = [0u32; BCS_MEM_COPY_DWORDS * 2];
                                let n = xe_emit_bcs_mem_copy(
                                    &mut tmp,
                                    src.wrapping_add(rem),
                                    dst.wrapping_add(rem),
                                    chunk,
                                );
                                if n == 0 {
                                    return Err(ZeResult::ErrorInvalidSize);
                                }
                                dwords.extend_from_slice(&tmp[..n]);
                                if dwords.len().saturating_mul(4) > SCRATCH_BATCH_SIZE {
                                    return Err(ZeResult::ErrorOutOfDeviceMemory);
                                }
                            }
                        } else {
                            let mut off = 0u64;
                            while off < *size {
                                let chunk = (*size - off).min(MAX_BCS_CHUNK);
                                let mut tmp = [0u32; BCS_MEM_COPY_DWORDS * 2];
                                let n = xe_emit_bcs_mem_copy(
                                    &mut tmp,
                                    src.wrapping_add(off),
                                    dst.wrapping_add(off),
                                    chunk,
                                );
                                if n == 0 {
                                    return Err(ZeResult::ErrorInvalidSize);
                                }
                                dwords.extend_from_slice(&tmp[..n]);
                                if dwords.len().saturating_mul(4) > SCRATCH_BATCH_SIZE {
                                    return Err(ZeResult::ErrorOutOfDeviceMemory);
                                }
                                off += chunk;
                            }
                        }
                    }
                }
                RecordedCommand::MemoryFill {
                    dst,
                    pattern,
                    size,
                    ..
                } => {
                    if *size > 0 && !pattern.is_empty() {
                        if pattern.len() == 1 {
                            let mut off = 0u64;
                            while off < *size {
                                let chunk = (*size - off).min(MAX_BCS_CHUNK);
                                let mut tmp = [0u32; BCS_MEM_SET_DWORDS * 2];
                                let n = xe_emit_bcs_mem_set(
                                    &mut tmp,
                                    dst.wrapping_add(off),
                                    chunk,
                                    pattern[0],
                                );
                                if n == 0 {
                                    return Err(ZeResult::ErrorInvalidSize);
                                }
                                dwords.extend_from_slice(&tmp[..n]);
                                if dwords.len().saturating_mul(4) > SCRATCH_BATCH_SIZE {
                                    return Err(ZeResult::ErrorOutOfDeviceMemory);
                                }
                                off += chunk;
                            }
                        } else {
                            // Multi-byte pattern fill (2/4/8..4096 B) scheduled in-order via MI_NOOP ID
                            let fill_idx = deferred_fills.len();
                            if fill_idx > 0x003f_ffff {
                                return Err(ZeResult::ErrorOutOfDeviceMemory);
                            }
                            deferred_fills.push((*dst, *size, pattern.clone()));
                            dwords.push(XE_CMD_MI_NOOP | MI_NOOP_DEFERRED_FILL_FLAG | (fill_idx as u32));
                        }
                    }
                }
                RecordedCommand::Barrier { .. } => {
                    let mut pc = [0u32; PIPE_CONTROL_DWORDS];
                    let n = xe_emit_pipe_control(&mut pc, 0, 0, true, true);
                    dwords.extend_from_slice(&pc[..n]);
                }
                RecordedCommand::SignalEvent { event } => {
                    let mut tmp = [0u32; MI_STORE_DATA_IMM_DWORDS];
                    let n = xe_emit_mi_store_data_imm(
                        &mut tmp,
                        event_base_va + (event.raw() & 0xff) * 8,
                        1,
                    );
                    dwords.extend_from_slice(&tmp[..n]);
                }
                RecordedCommand::WaitOnEvents { wait_events } => {
                    for ev in wait_events {
                        let mut tmp = [0u32; MI_SEMAPHORE_WAIT_DWORDS];
                        let n = xe_emit_mi_semaphore_wait(
                            &mut tmp,
                            event_base_va + (ev.raw() & 0xff) * 8,
                            1,
                            MI_SEMAPHORE_SAD_GTE,
                        );
                        dwords.extend_from_slice(&tmp[..n]);
                    }
                }
                RecordedCommand::EventReset { event } => {
                    let mut tmp = [0u32; MI_STORE_DATA_IMM_DWORDS];
                    let n = xe_emit_mi_store_data_imm(
                        &mut tmp,
                        event_base_va + (event.raw() & 0xff) * 8,
                        0,
                    );
                    dwords.extend_from_slice(&tmp[..n]);
                }
            }
        }

        // Emit final post-sync fence write via PIPE_CONTROL (CCS) or MI_FLUSH_DW (BCS)
        let engine_class = if queue_ordinal == 1 && !has_compute {
            let mut fl = [0u32; MI_FLUSH_DW_DWORDS];
            let n = xe_emit_mi_flush_dw(&mut fl, fence_va, token, true);
            dwords.extend_from_slice(&fl[..n]);
            XE_ENGINE_CLASS_BCS
        } else {
            let mut pc = [0u32; PIPE_CONTROL_DWORDS];
            let n = xe_emit_pipe_control(&mut pc, fence_va, token, true, true);
            dwords.extend_from_slice(&pc[..n]);
            XE_ENGINE_CLASS_CCS
        };

        let mut end = [0u32; MI_BATCH_BUFFER_END_DWORDS];
        xe_emit_mi_batch_buffer_end(&mut end);
        dwords.extend_from_slice(&end);

        // Upload batch buffer bytes into PPGTT-mapped memory
        let batch_byte_len = dwords.len().saturating_mul(4);
        if batch_byte_len > SCRATCH_BATCH_SIZE {
            return Err(ZeResult::ErrorOutOfDeviceMemory);
        }
        let mut batch_bytes = Vec::with_capacity(batch_byte_len);
        for &dw in &dwords {
            batch_bytes.extend_from_slice(&dw.to_le_bytes());
        }
        self.write_va(device_idx, batch_va, &batch_bytes)?;

        // Submit through GuC CTB H2G
        let ctx_id = (device_idx as u32) * 4 + if engine_class == XE_ENGINE_CLASS_BCS { 1 } else { 0 };
        let guc_fence = self.devices[device_idx]
            .guc
            .submit_h2g_sched(ctx_id, engine_class, batch_va)?;
        self.stats.h2g_messages += 1;

        // Execute batch buffer in virtual Command Streamer
        self.execute_batch_dwords(device_idx, batch_va, dwords.len(), &deferred_fills)?;

        // Verify post-sync fence landed in PPGTT memory
        let mut fence_read = [0u8; 8];
        self.read_va(device_idx, fence_va, &mut fence_read)?;
        if u64::from_le_bytes(fence_read) != token {
            return Err(ZeResult::ErrorDeviceLost);
        }

        // Emit GuC G2H completion response
        self.devices[device_idx].guc.emit_g2h_complete(guc_fence)?;
        self.stats.g2h_responses += 1;
        self.completed_tokens.push(token);
        Ok(token)
    }

    fn synchronize_submission(&mut self, token: u64, _timeout_ns: u64) -> Result<(), ZeResult> {
        if self.completed_tokens.contains(&token) {
            Ok(())
        } else {
            Err(ZeResult::NotReady)
        }
    }

    fn synchronize_queue(
        &mut self,
        device_idx: usize,
        _queue_ordinal: u32,
        _timeout_ns: u64,
    ) -> Result<(), ZeResult> {
        if device_idx >= self.devices.len() {
            return Err(ZeResult::ErrorInvalidArgument);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level_zero::{
        LevelZeroRuntime, ZeCommandListDesc, ZeCommandQueueDesc, ZeContextDesc,
        ZeDeviceMemAllocDesc, ZeFenceDesc, ZeGroupCount, ZeHostMemAllocDesc, ZeModuleFormat,
    };
    use crate::zebin::ZeBinBuilder;

    fn build_gcl_step_zebin() -> Vec<u8> {
        let ze_info = r#"
kernels:
  - name: gcl_step
    execution_env:
      grf_count: 128
      simd_size: 32
      slm_size: 0
      private_size: 0
      has_barriers: false
    payload_arguments:
      - arg_type: arg_bypointer
        arg_index: 0
        offset: 0
        size: 8
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 1
        offset: 8
        size: 4
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 2
        offset: 12
        size: 4
        addrmode: stateless
"#;
        ZeBinBuilder::new()
            .add_kernel("gcl_step", vec![0x61; 64])
            .ze_info(ze_info)
            .build()
    }

    #[test]
    fn virtual_xe_fleet_covers_d270_160_480_and_all_battlemage_skus() {
        let mut rt = LevelZeroRuntime::new(VirtualXeBackend::default());
        rt.ze_init(0).unwrap();
        let drv = rt.ze_driver_get().unwrap()[0];
        let devs = rt.ze_device_get(drv).unwrap();
        assert_eq!(devs.len(), 19);

        let expected = [
            ("D270", 0xD270u32, 160 * GIB, XE_VA_BITS_57, "LPDDR5X"),
            ("D270", 0xD271, 480 * GIB, XE_VA_BITS_57, "LPDDR5X"),
            ("B70", 0xE212, 32 * GIB, XE_VA_BITS_48, "GDDR6"),
            ("B60", 0xE211, 24 * GIB, XE_VA_BITS_48, "GDDR6"),
            ("B580", 0xE20B, 12 * GIB, XE_VA_BITS_48, "GDDR6"),
            ("B570", 0xE20C, 10 * GIB, XE_VA_BITS_48, "GDDR6"),
            ("Max 1550", 0x0BD5, 128 * GIB, XE_VA_BITS_57, "HBM2e"),
            ("Max 1100", 0x0BD6, 48 * GIB, XE_VA_BITS_57, "HBM2e"),
            ("Flex 170", 0x56C0, 16 * GIB, XE_VA_BITS_48, "GDDR6"),
            ("Flex 140", 0x56C1, 12 * GIB, XE_VA_BITS_48, "GDDR6"),
            ("A770", 0x56A0, 16 * GIB, XE_VA_BITS_48, "GDDR6"),
            ("A750", 0x56A1, 8 * GIB, XE_VA_BITS_48, "GDDR6"),
            ("Pro A60", 0x56B1, 6 * GIB, XE_VA_BITS_48, "GDDR6"),
            ("Celestial", 0xE310, 24 * GIB, XE_VA_BITS_48, "GDDR7"),
            ("Xe3P Server", 0xE3C0, 288 * GIB, XE_VA_BITS_57, "HBM3e"),
            ("Xe3P Pro", 0xE3D0, 64 * GIB, XE_VA_BITS_57, "LPDDR5X"),
            ("Iris", 0x9A49, 4 * GIB, XE_VA_BITS_48, "LPDDR5"),
            ("A380", 0x56A5, 6 * GIB, XE_VA_BITS_48, "GDDR6"),
            ("A580", 0x56A2, 8 * GIB, XE_VA_BITS_48, "GDDR6"),
        ];
        for (i, (needle, dev_id, vram, va_bits, mem_needle)) in expected.iter().enumerate() {
            let props = rt.ze_device_get_properties(devs[i]).unwrap();
            assert!(props.name_str().contains(needle), "slot {i}: {}", props.name_str());
            assert_eq!(props.device_id, *dev_id);
            assert_eq!(props.max_mem_alloc_size, *vram);
            assert_eq!(rt.backend().device_va_bits(i), Some(*va_bits));
            let mprops = rt.ze_device_get_memory_properties(devs[i]).unwrap();
            assert_eq!(mprops[0].total_size, *vram);
            assert!(mprops[0].name_str().contains(mem_needle));
            let qgroups = rt.ze_device_get_command_queue_group_properties(devs[i]).unwrap();
            assert_eq!(qgroups.len(), 2); // CCS + BCS
        }
    }

    #[test]
    fn virtual_xe_57bit_ppgtt_480gib_d270_alloc_fill_copy_and_compute_walker() {
        let mut rt = LevelZeroRuntime::new(VirtualXeBackend::default());
        rt.ze_init(0).unwrap();
        let drv = rt.ze_driver_get().unwrap()[0];
        let devs = rt.ze_device_get(drv).unwrap();
        let d270_480 = devs[1]; // 480 GiB Xe3P D270 (57-bit VA)

        let ctx = rt.ze_context_create(drv, &ZeContextDesc::default()).unwrap();
        let ddesc = ZeDeviceMemAllocDesc::default();

        // Allocate 400 GiB block (maps 400 x 1 GiB leaf PTEs in 5-level PPGTT!)
        let big_va = rt.ze_mem_alloc_device(ctx, &ddesc, 400 * GIB, PAGE_1G, d270_480).unwrap();
        assert!(big_va >= (1u64 << 48), "D270 VA should exercise PML5 (>48-bit)");
        assert!(rt.backend().stats().ppgtt_1g_pages_mapped >= 400);

        // Query allocation properties
        let (aprops, owner) = rt.ze_mem_get_alloc_properties(ctx, big_va + 250 * GIB).unwrap();
        assert_eq!(aprops.mem_type, ZeMemoryType::Device);
        assert_eq!(owner, Some(d270_480));
        assert_eq!(aprops.page_size, PAGE_1G);

        // Write & execute gcl_step at offset 350 GiB inside the 400 GiB allocation!
        let n_words = 128u32;
        let steps = 7u32;
        let work_va = big_va + 350 * GIB;
        let input: Vec<u32> = (0..n_words).map(|i| i.wrapping_mul(0x9e37_79b9) ^ 0x42).collect();
        let mut expected = input.clone();
        for (i, x) in expected.iter_mut().enumerate() {
            for _ in 0..steps {
                *x = x.wrapping_mul(1664525).wrapping_add(1013904223) ^ (i as u32);
            }
        }
        let mut raw_in = Vec::with_capacity(input.len() * 4);
        for &w in &input {
            raw_in.extend_from_slice(&w.to_le_bytes());
        }
        rt.backend_mut().write_va(1, work_va, &raw_in).unwrap();

        // Load ZEBin + launch kernel via real COMPUTE_WALKER + GuC CTB
        let zebin = build_gcl_step_zebin();
        let module = rt
            .ze_module_create(ctx, d270_480, ZeModuleFormat::Native, &zebin)
            .unwrap();
        let kernel = rt.ze_kernel_create(module, "gcl_step").unwrap();
        rt.ze_kernel_set_group_size(kernel, 64, 1, 1).unwrap();
        rt.ze_kernel_set_argument_value(kernel, 0, &work_va.to_le_bytes()).unwrap();
        rt.ze_kernel_set_argument_value(kernel, 1, &n_words.to_le_bytes()).unwrap();
        rt.ze_kernel_set_argument_value(kernel, 2, &steps.to_le_bytes()).unwrap();

        let q = rt
            .ze_command_queue_create(ctx, d270_480, &ZeCommandQueueDesc::default())
            .unwrap();
        let cl = rt
            .ze_command_list_create(ctx, d270_480, &ZeCommandListDesc::default())
            .unwrap();
        rt.ze_command_list_append_launch_kernel(
            cl,
            kernel,
            ZeGroupCount {
                group_count_x: 2,
                group_count_y: 1,
                group_count_z: 1,
            },
            None,
            &[],
        )
        .unwrap();
        rt.ze_command_list_close(cl).unwrap();

        let fence = rt.ze_fence_create(q, &ZeFenceDesc::default()).unwrap();
        rt.ze_command_queue_execute_command_lists(q, &[cl], Some(fence))
            .unwrap();
        rt.ze_fence_host_synchronize(fence, u64::MAX).unwrap();

        // Read back from 350 GiB offset and verify bit-exact result!
        let mut raw_out = vec![0u8; raw_in.len()];
        rt.backend_mut().read_va(1, work_va, &mut raw_out).unwrap();
        let got: Vec<u32> = raw_out
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
            .collect();
        assert_eq!(got, expected);

        let st = rt.backend().stats();
        assert_eq!(st.ccs_walkers_executed, 1);
        assert!(st.pipe_controls_executed >= 2);
        assert!(st.h2g_messages >= 13); // 12 LRC registrations + 1 sched
        assert_eq!(st.h2g_messages, st.g2h_responses);

        // Verify unmapping causes a PPGTT page fault on read
        rt.ze_mem_free(ctx, big_va).unwrap();
        let mut fault_buf = [0u8; 4];
        assert_eq!(
            rt.backend_mut().read_va(1, work_va, &mut fault_buf),
            Err(ZeResult::ErrorDeviceLost)
        );
    }

    #[test]
    fn virtual_xe_immediate_cmdlist_bcs_fill_copy_and_p2p() {
        let mut rt = LevelZeroRuntime::new(VirtualXeBackend::default());
        rt.ze_init(0).unwrap();
        let drv = rt.ze_driver_get().unwrap()[0];
        let devs = rt.ze_device_get(drv).unwrap();
        let d270 = devs[0];
        let b60 = devs[3];

        assert!(rt.ze_device_can_access_peer(d270, b60).unwrap());

        let ctx = rt.ze_context_create(drv, &ZeContextDesc::default()).unwrap();
        let ddesc = ZeDeviceMemAllocDesc::default();
        let hdesc = ZeHostMemAllocDesc::default();

        let shared_va = rt
            .ze_mem_alloc_shared(ctx, &ddesc, &hdesc, 8192, 4096, d270)
            .unwrap();
        let dst_b60 = rt.ze_mem_alloc_device(ctx, &ddesc, 8192, 4096, b60).unwrap();

        let (sprops, _) = rt.ze_mem_get_alloc_properties(ctx, shared_va).unwrap();
        assert_eq!(sprops.mem_type, ZeMemoryType::Shared);

        // Use BCS (ordinal 1) immediate command list: fill on D270, P2P copy to Arc Pro B60!
        let mut bcs_qdesc = ZeCommandQueueDesc::default();
        bcs_qdesc.ordinal = 1;
        let imm = rt
            .ze_command_list_create_immediate(ctx, d270, &bcs_qdesc)
            .unwrap();

        rt.ze_command_list_append_memory_fill(imm, shared_va, &[0x5A], 4096, None, &[])
            .unwrap();
        rt.ze_command_list_append_memory_copy(imm, dst_b60, shared_va, 4096, None, &[])
            .unwrap();

        let mut verify = vec![0u8; 4096];
        rt.backend_mut().read_va(3, dst_b60, &mut verify).unwrap();
        assert!(verify.iter().all(|&b| b == 0x5A));

        let st = rt.backend().stats();
        assert_eq!(st.bcs_fills_executed, 1);
        assert_eq!(st.bcs_copies_executed, 1);
        assert_eq!(st.mi_flush_dw_executed, 2);
        assert_eq!(st.bytes_filled, 4096);
        assert_eq!(st.bytes_copied, 4096);
        // Immediate command lists must reject close/reset/queue-submit per Level Zero spec
        assert_eq!(
            rt.ze_command_list_close(imm),
            Err(ZeResult::ErrorInvalidCommandListType)
        );
        assert_eq!(
            rt.ze_command_list_reset(imm),
            Err(ZeResult::ErrorInvalidCommandListType)
        );
        let q = rt.ze_command_queue_create(ctx, d270, &bcs_qdesc).unwrap();
        assert_eq!(
            rt.ze_command_queue_execute_command_lists(q, &[imm], None),
            Err(ZeResult::ErrorInvalidCommandListType)
        );
    }
    #[test]
    fn virtual_xe_multibyte_fill_executes_strictly_in_order_within_batch() {
        let mut rt = LevelZeroRuntime::new(VirtualXeBackend::default());
        rt.ze_init(0).unwrap();
        let drv = rt.ze_driver_get().unwrap()[0];
        let dev = rt.ze_device_get(drv).unwrap()[0];
        let ctx = rt.ze_context_create(drv, &ZeContextDesc::default()).unwrap();
        let ddesc = ZeDeviceMemAllocDesc::default();
        let buf_a = rt.ze_mem_alloc_device(ctx, &ddesc, 4096, 4096, dev).unwrap();
        let buf_b = rt.ze_mem_alloc_device(ctx, &ddesc, 4096, 4096, dev).unwrap();
        let buf_c = rt.ze_mem_alloc_device(ctx, &ddesc, 4096, 4096, dev).unwrap();
        let initial = [0x11u8; 64];
        rt.backend_mut().write_va(0, buf_a, &initial).unwrap();
        let q = rt
            .ze_command_queue_create(ctx, dev, &ZeCommandQueueDesc::default())
            .unwrap();
        let cl = rt
            .ze_command_list_create(ctx, dev, &ZeCommandListDesc::default())
            .unwrap();
        // 1) Copy ORIGINAL A -> B
        rt.ze_command_list_append_memory_copy(cl, buf_b, buf_a, 64, None, &[])
            .unwrap();
        // 2) Overwrite A with multi-byte pattern [1, 2, 3, 4]
        let pat = [0x01u8, 0x02, 0x03, 0x04];
        rt.ze_command_list_append_memory_fill(cl, buf_a, &pat, 64, None, &[])
            .unwrap();
        // 3) Copy NEW A -> C
        rt.ze_command_list_append_memory_copy(cl, buf_c, buf_a, 64, None, &[])
            .unwrap();
        rt.ze_command_list_close(cl).unwrap();
        rt.ze_command_queue_execute_command_lists(q, &[cl], None)
            .unwrap();
        let mut out_a = [0u8; 64];
        let mut out_b = [0u8; 64];
        let mut out_c = [0u8; 64];
        rt.backend_mut().read_va(0, buf_a, &mut out_a).unwrap();
        rt.backend_mut().read_va(0, buf_b, &mut out_b).unwrap();
        rt.backend_mut().read_va(0, buf_c, &mut out_c).unwrap();
        assert_eq!(out_b, initial, "B must receive A's original contents before multi-byte fill");
        for i in 0..64 {
            assert_eq!(out_a[i], pat[i % 4]);
            assert_eq!(out_c[i], pat[i % 4]);
        }
    }
    #[test]
    fn virtual_xe_overlapping_and_cross_page_boundary_bcs_copy() {
        let mut rt = LevelZeroRuntime::new(VirtualXeBackend::default());
        rt.ze_init(0).unwrap();
        let drv = rt.ze_driver_get().unwrap()[0];
        let d270 = rt.ze_device_get(drv).unwrap()[1]; // 480 GiB D270 (1G/2M/64K/4K pages)
        let ctx = rt.ze_context_create(drv, &ZeContextDesc::default()).unwrap();
        let ddesc = ZeDeviceMemAllocDesc::default();
        // Allocate 2 GiB (uses 1 GiB huge pages) + 12 KiB (uses 4 KiB pages)
        let huge = rt.ze_mem_alloc_device(ctx, &ddesc, 2 * GIB, PAGE_1G, d270).unwrap();
        let small = rt.ze_mem_alloc_device(ctx, &ddesc, 12 * 1024, PAGE_4K, d270).unwrap();
        // Cross 1 GiB boundary: [1 GiB - 37 .. 1 GiB + 5000]
        let cross_va = huge + PAGE_1G - 37;
        let len = 5037usize;
        let src_data: Vec<u8> = (0..len).map(|i| ((i * 31 + 7) & 0xff) as u8).collect();
        rt.backend_mut().write_va(1, cross_va, &src_data).unwrap();
        let q = rt
            .ze_command_queue_create(ctx, d270, &ZeCommandQueueDesc::default())
            .unwrap();
        let cl = rt
            .ze_command_list_create(ctx, d270, &ZeCommandListDesc::default())
            .unwrap();
        // Unaligned copy across 1 GiB boundary into 4 KiB pages (crossing 4 KiB boundaries too)
        let dst_small = small + 19;
        rt.ze_command_list_append_memory_copy(cl, dst_small, cross_va, len as u64, None, &[])
            .unwrap();
        // Overlapping forward copy (dst = src + 13) inside `small`
        rt.ze_command_list_append_memory_copy(cl, dst_small + 13, dst_small, 256, None, &[])
            .unwrap();
        rt.ze_command_list_close(cl).unwrap();
        rt.ze_command_queue_execute_command_lists(q, &[cl], None)
            .unwrap();
        let mut got_overlap = vec![0u8; 256];
        rt.backend_mut()
            .read_va(1, dst_small + 13, &mut got_overlap)
            .unwrap();
        assert_eq!(got_overlap, src_data[..256]);
    }
    #[test]
    fn virtual_xe_event_slot_zero_does_not_collide_with_submission_fence() {
        let mut backend = VirtualXeBackend::default();
        // EventHandle(256) has (raw & 0xff) == 0; must NOT clobber submission post-sync fence_va + 0
        let ev_zero_slot = crate::level_zero::EventHandle(256);
        let cmds = [
            RecordedCommand::EventReset { event: ev_zero_slot },
            RecordedCommand::SignalEvent { event: ev_zero_slot },
        ];
        let tok = backend.submit_commands(0, 0, &cmds).unwrap();
        backend.synchronize_submission(tok, u64::MAX).unwrap();
    }

    #[test]
    fn virtual_xe_all_16_gpus_ppgtt_zebin_walker_bcs_and_p2p_properties() {
        let mut rt = LevelZeroRuntime::new(VirtualXeBackend::default());
        rt.ze_init(0).unwrap();
        let drv = rt.ze_driver_get().unwrap()[0];
        let devs = rt.ze_device_get(drv).unwrap();
        assert_eq!(devs.len(), 19);

        let ctx = rt.ze_context_create(drv, &ZeContextDesc::default()).unwrap();
        let ddesc = ZeDeviceMemAllocDesc::default();
        let hdesc = ZeHostMemAllocDesc::default();
        let zebin = build_gcl_step_zebin();

        // Verify 57-bit vs 48-bit PPGTT allocation + ZEBin COMPUTE_WALKER + BCS_MEM_COPY on every device
        for (i, &dev) in devs.iter().enumerate() {
            let va_bits = rt.backend().device_va_bits(i).unwrap();
            let dev_buf = rt.ze_mem_alloc_device(ctx, &ddesc, 4096, 4096, dev).unwrap();
            if va_bits == XE_VA_BITS_57 {
                assert!(dev_buf >= (1u64 << 48), "slot {i} expected 57-bit PML5 VA");
            } else {
                assert!(dev_buf < (1u64 << 48), "slot {i} expected 48-bit VA");
            }
            let host_buf = rt.ze_mem_alloc_host(ctx, &hdesc, 4096, 4096).unwrap();

            let n_words = 64u32;
            let steps = 5u32;
            let input: Vec<u32> = (0..n_words).map(|k| k.wrapping_mul(2654435761) ^ (i as u32)).collect();
            let mut expected = input.clone();
            for (idx, x) in expected.iter_mut().enumerate() {
                for _ in 0..steps {
                    *x = x.wrapping_mul(1664525).wrapping_add(1013904223) ^ (idx as u32);
                }
            }
            let mut raw_in = Vec::with_capacity(input.len() * 4);
            for &w in &input {
                raw_in.extend_from_slice(&w.to_le_bytes());
            }
            rt.backend_mut().write_va(i, host_buf, &raw_in).unwrap();

            let module = rt.ze_module_create(ctx, dev, ZeModuleFormat::Native, &zebin).unwrap();
            let kernel = rt.ze_kernel_create(module, "gcl_step").unwrap();
            rt.ze_kernel_set_group_size(kernel, 64, 1, 1).unwrap();
            rt.ze_kernel_set_argument_value(kernel, 0, &dev_buf.to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(kernel, 1, &n_words.to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(kernel, 2, &steps.to_le_bytes()).unwrap();

            let q = rt.ze_command_queue_create(ctx, dev, &ZeCommandQueueDesc::default()).unwrap();
            let cl = rt.ze_command_list_create(ctx, dev, &ZeCommandListDesc::default()).unwrap();
            rt.ze_command_list_append_memory_copy(cl, dev_buf, host_buf, 256, None, &[]).unwrap();
            rt.ze_command_list_append_barrier(cl, None, &[]).unwrap();
            rt.ze_command_list_append_launch_kernel(
                cl,
                kernel,
                ZeGroupCount { group_count_x: 1, group_count_y: 1, group_count_z: 1 },
                None,
                &[],
            ).unwrap();
            rt.ze_command_list_append_barrier(cl, None, &[]).unwrap();
            rt.ze_command_list_append_memory_copy(cl, host_buf, dev_buf, 256, None, &[]).unwrap();
            rt.ze_command_list_close(cl).unwrap();

            let fence = rt.ze_fence_create(q, &ZeFenceDesc::default()).unwrap();
            rt.ze_command_queue_execute_command_lists(q, &[cl], Some(fence)).unwrap();
            rt.ze_fence_host_synchronize(fence, u64::MAX).unwrap();

            let mut raw_out = vec![0u8; 256];
            rt.backend_mut().read_va(i, host_buf, &mut raw_out).unwrap();
            let got: Vec<u32> = raw_out
                .chunks_exact(4)
                .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
                .collect();
            assert_eq!(got, expected, "mismatch on virtual GPU slot {i}");

            rt.ze_mem_free(ctx, dev_buf).unwrap();
            rt.ze_mem_free(ctx, host_buf).unwrap();
        }

        // Verify 1 GiB huge-page mapping on Xe-HPC Max 1550 [6] & Xe3P Server 288 GiB [14]
        let pages_before = rt.backend().stats().ppgtt_1g_pages_mapped;
        let max_va = rt.ze_mem_alloc_device(ctx, &ddesc, 64 * GIB, PAGE_1G, devs[6]).unwrap();
        let srv_va = rt.ze_mem_alloc_device(ctx, &ddesc, 200 * GIB, PAGE_1G, devs[14]).unwrap();
        assert_eq!(rt.backend().stats().ppgtt_1g_pages_mapped, pages_before + 264);
        let (srv_props, srv_owner) = rt.ze_mem_get_alloc_properties(ctx, srv_va + 150 * GIB).unwrap();
        assert_eq!(srv_props.page_size, PAGE_1G);
        assert_eq!(srv_owner, Some(devs[14]));
        rt.ze_mem_free(ctx, max_va).unwrap();
        rt.ze_mem_free(ctx, srv_va).unwrap();

        // Verify P2P properties: Xe-Link coherent fabric for Max 1550 <-> Max 1100 and Xe3P Server <-> Xe3P Pro
        let p2p_hpc = rt.ze_device_get_p2p_properties(devs[6], devs[7]).unwrap();
        assert_ne!(p2p_hpc.flags & ZE_DEVICE_P2P_PROPERTY_FLAG_ACCESS, 0);
        assert_ne!(p2p_hpc.flags & ZE_DEVICE_P2P_PROPERTY_FLAG_ATOMICS, 0);
        assert_ne!(p2p_hpc.flags & ZE_DEVICE_P2P_PROPERTY_FLAG_XELINK, 0);

        let p2p_xe3p = rt.ze_device_get_p2p_properties(devs[14], devs[15]).unwrap();
        assert_ne!(p2p_xe3p.flags & ZE_DEVICE_P2P_PROPERTY_FLAG_XELINK, 0);

        // PCIe-only peer access for Alchemist A770 [10] <-> Flex 170 [8]
        let p2p_pcie = rt.ze_device_get_p2p_properties(devs[10], devs[8]).unwrap();
        assert_eq!(p2p_pcie.flags, ZE_DEVICE_P2P_PROPERTY_FLAG_ACCESS);
    }

    #[test]
    fn virtual_xe_bcs_mem_copy_splits_above_16gib_on_d270_480gib() {
        let mut rt = LevelZeroRuntime::new(VirtualXeBackend::default());
        rt.ze_init(0).unwrap();
        let drv = rt.ze_driver_get().unwrap()[0];
        let d270_480 = rt.ze_device_get(drv).unwrap()[1]; // 480 GiB D270 (57-bit VA)
        let ctx = rt.ze_context_create(drv, &ZeContextDesc::default()).unwrap();
        let ddesc = ZeDeviceMemAllocDesc::default();

        // Test 1: 16 GiB + 4096 B copy across the 16 GiB BCS packet boundary
        let size_16g_plus = 16 * GIB + 4096;
        let src_a = rt
            .ze_mem_alloc_device(ctx, &ddesc, size_16g_plus, PAGE_1G, d270_480)
            .unwrap();
        let dst_a = rt
            .ze_mem_alloc_device(ctx, &ddesc, size_16g_plus, PAGE_1G, d270_480)
            .unwrap();

        let sentinel_start: [u8; 64] = core::array::from_fn(|i| (i as u8).wrapping_mul(17).wrapping_add(3));
        let sentinel_cross: [u8; 128] = core::array::from_fn(|i| (i as u8).wrapping_mul(29).wrapping_add(0x55));
        let sentinel_end: [u8; 64] = core::array::from_fn(|i| (i as u8).wrapping_mul(43).wrapping_add(0xA1));
        let pre_dst_stale = [0xEEu8; 64];

        rt.backend_mut().write_va(1, src_a, &sentinel_start).unwrap();
        rt.backend_mut()
            .write_va(1, src_a + 16 * GIB - 64, &sentinel_cross)
            .unwrap();
        rt.backend_mut()
            .write_va(1, src_a + size_16g_plus - 64, &sentinel_end)
            .unwrap();
        // Pre-populate a dst page whose corresponding src page is unallocated (must become 0!)
        rt.backend_mut()
            .write_va(1, dst_a + 8 * GIB, &pre_dst_stale)
            .unwrap();

        let mut bcs_qdesc = ZeCommandQueueDesc::default();
        bcs_qdesc.ordinal = 1;
        let q = rt.ze_command_queue_create(ctx, d270_480, &bcs_qdesc).unwrap();
        let cl = rt
            .ze_command_list_create(ctx, d270_480, &ZeCommandListDesc::default())
            .unwrap();
        rt.ze_command_list_append_memory_copy(cl, dst_a, src_a, size_16g_plus, None, &[])
            .unwrap();
        rt.ze_command_list_close(cl).unwrap();
        rt.ze_command_queue_execute_command_lists(q, &[cl], None)
            .unwrap();

        let st = rt.backend().stats().clone();
        assert!(st.bcs_copies_executed >= 2, "expected split into >= 2 BCS packets, got {}", st.bcs_copies_executed);
        assert_eq!(st.bytes_copied, size_16g_plus);

        let mut got_start = [0u8; 64];
        let mut got_cross = [0u8; 128];
        let mut got_end = [0u8; 64];
        let mut got_cleared = [0xFFu8; 64];
        rt.backend_mut().read_va(1, dst_a, &mut got_start).unwrap();
        rt.backend_mut()
            .read_va(1, dst_a + 16 * GIB - 64, &mut got_cross)
            .unwrap();
        rt.backend_mut()
            .read_va(1, dst_a + size_16g_plus - 64, &mut got_end)
            .unwrap();
        rt.backend_mut()
            .read_va(1, dst_a + 8 * GIB, &mut got_cleared)
            .unwrap();
        assert_eq!(got_start, sentinel_start);
        assert_eq!(got_cross, sentinel_cross);
        assert_eq!(got_end, sentinel_end);
        assert_eq!(got_cleared, [0u8; 64], "stale destination page must be cleared when source is zero");

        rt.ze_mem_free(ctx, src_a).unwrap();
        rt.ze_mem_free(ctx, dst_a).unwrap();

        // Test 2: 40 GiB copy (3 BCS packets: 16G + 16G + 8G)
        let size_40g = 40 * GIB;
        let src_40 = rt
            .ze_mem_alloc_device(ctx, &ddesc, size_40g, PAGE_1G, d270_480)
            .unwrap();
        let dst_40 = rt
            .ze_mem_alloc_device(ctx, &ddesc, size_40g, PAGE_1G, d270_480)
            .unwrap();
        rt.backend_mut()
            .write_va(1, src_40 + 16 * GIB - 32, &sentinel_cross[..64])
            .unwrap();
        rt.backend_mut()
            .write_va(1, src_40 + 32 * GIB - 32, &sentinel_cross[64..])
            .unwrap();

        let copies_before_40 = rt.backend().stats().bcs_copies_executed;
        let bytes_before_40 = rt.backend().stats().bytes_copied;
        rt.ze_command_list_reset(cl).unwrap();
        rt.ze_command_list_append_memory_copy(cl, dst_40, src_40, size_40g, None, &[])
            .unwrap();
        rt.ze_command_list_close(cl).unwrap();
        rt.ze_command_queue_execute_command_lists(q, &[cl], None)
            .unwrap();

        assert_eq!(rt.backend().stats().bcs_copies_executed - copies_before_40, 3);
        assert_eq!(rt.backend().stats().bytes_copied - bytes_before_40, size_40g);

        let mut got_b1 = [0u8; 64];
        let mut got_b2 = [0u8; 64];
        rt.backend_mut()
            .read_va(1, dst_40 + 16 * GIB - 32, &mut got_b1)
            .unwrap();
        rt.backend_mut()
            .read_va(1, dst_40 + 32 * GIB - 32, &mut got_b2)
            .unwrap();
        assert_eq!(got_b1, sentinel_cross[..64]);
        assert_eq!(got_b2, sentinel_cross[64..]);

        rt.ze_mem_free(ctx, src_40).unwrap();
        rt.ze_mem_free(ctx, dst_40).unwrap();

        // Test 3: 200 GiB copy + 200 GiB zero-fill on 480 GiB D270 (13 BCS packets)
        let size_200g = 200 * GIB;
        let src_200 = rt
            .ze_mem_alloc_device(ctx, &ddesc, size_200g, PAGE_1G, d270_480)
            .unwrap();
        let dst_200 = rt
            .ze_mem_alloc_device(ctx, &ddesc, size_200g, PAGE_1G, d270_480)
            .unwrap();

        for idx in 0..12u64 {
            let off = (idx + 1) * 16 * GIB - 64;
            rt.backend_mut()
                .write_va(1, src_200 + off, &sentinel_cross)
                .unwrap();
        }
        rt.backend_mut()
            .write_va(1, src_200 + size_200g - 64, &sentinel_end)
            .unwrap();

        let copies_before_200 = rt.backend().stats().bcs_copies_executed;
        let bytes_before_200 = rt.backend().stats().bytes_copied;
        rt.ze_command_list_reset(cl).unwrap();
        rt.ze_command_list_append_memory_copy(cl, dst_200, src_200, size_200g, None, &[])
            .unwrap();
        rt.ze_command_list_close(cl).unwrap();
        rt.ze_command_queue_execute_command_lists(q, &[cl], None)
            .unwrap();

        assert_eq!(rt.backend().stats().bcs_copies_executed - copies_before_200, 13);
        assert_eq!(rt.backend().stats().bytes_copied - bytes_before_200, size_200g);

        for idx in 0..12u64 {
            let off = (idx + 1) * 16 * GIB - 64;
            let mut got = [0u8; 128];
            rt.backend_mut().read_va(1, dst_200 + off, &mut got).unwrap();
            assert_eq!(got, sentinel_cross, "mismatch at 16 GiB boundary #{idx}");
        }
        let mut got_200_end = [0u8; 64];
        rt.backend_mut()
            .read_va(1, dst_200 + size_200g - 64, &mut got_200_end)
            .unwrap();
        assert_eq!(got_200_end, sentinel_end);

        // Sparse zero-fill over 200 GiB must clear populated pages in milliseconds without OOM
        rt.ze_command_list_reset(cl).unwrap();
        rt.ze_command_list_append_memory_fill(cl, dst_200, &[0u8], size_200g, None, &[])
            .unwrap();
        rt.ze_command_list_close(cl).unwrap();
        rt.ze_command_queue_execute_command_lists(q, &[cl], None)
            .unwrap();
        let mut check_zero = [0xFFu8; 128];
        rt.backend_mut()
            .read_va(1, dst_200 + 16 * GIB - 64, &mut check_zero)
            .unwrap();
        assert_eq!(check_zero, [0u8; 128]);

        rt.ze_mem_free(ctx, src_200).unwrap();
        rt.ze_mem_free(ctx, dst_200).unwrap();

        // Test 4: Overlapping upward shift > 16 GiB (dst > src) preserves data via reverse chunking
        let overlap_alloc = rt
            .ze_mem_alloc_device(ctx, &ddesc, 48 * GIB, PAGE_1G, d270_480)
            .unwrap();
        let overlap_len = 20 * GIB;
        let overlap_dst = overlap_alloc + 8 * GIB + 17;
        rt.backend_mut()
            .write_va(1, overlap_alloc + 16 * GIB - 64, &sentinel_cross)
            .unwrap();
        rt.backend_mut()
            .write_va(1, overlap_alloc + overlap_len - 64, &sentinel_end)
            .unwrap();
        rt.ze_command_list_reset(cl).unwrap();
        rt.ze_command_list_append_memory_copy(
            cl,
            overlap_dst,
            overlap_alloc,
            overlap_len,
            None,
            &[],
        )
        .unwrap();
        rt.ze_command_list_close(cl).unwrap();
        rt.ze_command_queue_execute_command_lists(q, &[cl], None)
            .unwrap();

        let mut got_ov_mid = [0u8; 128];
        let mut got_ov_end = [0u8; 64];
        rt.backend_mut()
            .read_va(1, overlap_dst + 16 * GIB - 64, &mut got_ov_mid)
            .unwrap();
        rt.backend_mut()
            .read_va(1, overlap_dst + overlap_len - 64, &mut got_ov_end)
            .unwrap();
        assert_eq!(got_ov_mid, sentinel_cross);
        assert_eq!(got_ov_end, sentinel_end);

        rt.ze_mem_free(ctx, overlap_alloc).unwrap();
        rt.ze_command_list_destroy(cl).unwrap();
        rt.ze_command_queue_destroy(q).unwrap();
        rt.ze_context_destroy(ctx).unwrap();
    }

    #[test]
    fn virtual_xe_unaligned_overlapping_bcs_copy_matches_memmove() {
        let mut rt = LevelZeroRuntime::new(VirtualXeBackend::default());
        rt.ze_init(0).unwrap();
        let drv = rt.ze_driver_get().unwrap()[0];
        let d270_480 = rt.ze_device_get(drv).unwrap()[1];
        let ctx = rt.ze_context_create(drv, &ZeContextDesc::default()).unwrap();
        let ddesc = ZeDeviceMemAllocDesc::default();

        let mut bcs_qdesc = ZeCommandQueueDesc::default();
        bcs_qdesc.ordinal = 1;
        let q = rt.ze_command_queue_create(ctx, d270_480, &bcs_qdesc).unwrap();
        let cl = rt
            .ze_command_list_create(ctx, d270_480, &ZeCommandListDesc::default())
            .unwrap();

        // Part A: < 16 GiB unaligned copy (1 MiB + 777) verified byte-for-byte vs copy_within
        let len_small = (1usize << 20) + 777; // 1_049_353
        let alloc_bytes = len_small + 8192;
        let buf_va = rt
            .ze_mem_alloc_device(ctx, &ddesc, alloc_bytes as u64, PAGE_4K, d270_480)
            .unwrap();

        let initial: Vec<u8> = (0..alloc_bytes)
            .map(|i| {
                let v = (i as u64).wrapping_mul(6364136223846793005).wrapping_add(1);
                ((v >> 24) ^ (v >> 48) ^ 0x3A) as u8
            })
            .collect();

        for &shift in &[1usize, 4097usize] {
            // Upward overlap (dst = src + shift)
            rt.backend_mut().write_va(1, buf_va, &initial).unwrap();
            let mut expected = initial.clone();
            expected.copy_within(0..len_small, shift);

            rt.ze_command_list_reset(cl).unwrap();
            rt.ze_command_list_append_memory_copy(
                cl,
                buf_va + shift as u64,
                buf_va,
                len_small as u64,
                None,
                &[],
            )
            .unwrap();
            rt.ze_command_list_close(cl).unwrap();
            rt.ze_command_queue_execute_command_lists(q, &[cl], None)
                .unwrap();

            let mut got = vec![0u8; alloc_bytes];
            rt.backend_mut().read_va(1, buf_va, &mut got).unwrap();
            assert_eq!(got, expected, "upward overlap mismatch for len={len_small} shift={shift}");

            // Downward overlap (dst = src - shift)
            rt.backend_mut().write_va(1, buf_va, &initial).unwrap();
            let mut expected_dn = initial.clone();
            expected_dn.copy_within(shift..shift + len_small, 0);

            rt.ze_command_list_reset(cl).unwrap();
            rt.ze_command_list_append_memory_copy(
                cl,
                buf_va,
                buf_va + shift as u64,
                len_small as u64,
                None,
                &[],
            )
            .unwrap();
            rt.ze_command_list_close(cl).unwrap();
            rt.ze_command_queue_execute_command_lists(q, &[cl], None)
                .unwrap();

            let mut got_dn = vec![0u8; alloc_bytes];
            rt.backend_mut().read_va(1, buf_va, &mut got_dn).unwrap();
            assert_eq!(got_dn, expected_dn, "downward overlap mismatch for len={len_small} shift={shift}");
        }
        rt.ze_mem_free(ctx, buf_va).unwrap();

        // Part B: > 16 GiB unaligned copy (16 GiB + 1 MiB + 777) with shift = 1 and shift = 4097
        let len_big = 16 * GIB + (len_small as u64);
        let big_va = rt
            .ze_mem_alloc_device(ctx, &ddesc, len_big + 16384, PAGE_1G, d270_480)
            .unwrap();

        let make_region = |base_off: u64, count: usize| -> Vec<u8> {
            (0..count)
                .map(|i| {
                    let k = base_off.wrapping_add(i as u64);
                    let v = k.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(0x5A);
                    ((v >> 32) ^ v) as u8
                })
                .collect()
        };

        let sentinel_offsets: Vec<(u64, usize)> = vec![
            (0, 8192),
            ((1u64 << 20) - 4096, 16384),           // around 1 MiB bulk/tail seam of second chunk
            ((len_small as u64) - 4096, 16384),     // around chunk boundary (1_049_353)
            (16 * GIB - 4096, 16384),               // around 16 GiB boundary
            (len_big - 8192, 8192 + 4097),          // around end of copy
        ];

        for &shift in &[1u64, 4097u64] {
            // Reset region to zero then populate sentinels
            rt.ze_command_list_reset(cl).unwrap();
            rt.ze_command_list_append_memory_fill(cl, big_va, &[0u8], len_big + 16384, None, &[])
                .unwrap();
            rt.ze_command_list_close(cl).unwrap();
            rt.ze_command_queue_execute_command_lists(q, &[cl], None)
                .unwrap();

            for &(off, cnt) in &sentinel_offsets {
                let data = make_region(off, cnt);
                rt.backend_mut().write_va(1, big_va + off, &data).unwrap();
            }

            // Upward overlap (dst = src + shift)
            rt.ze_command_list_reset(cl).unwrap();
            rt.ze_command_list_append_memory_copy(
                cl,
                big_va + shift,
                big_va,
                len_big,
                None,
                &[],
            )
            .unwrap();
            rt.ze_command_list_close(cl).unwrap();
            rt.ze_command_queue_execute_command_lists(q, &[cl], None)
                .unwrap();

            for &(off, cnt) in &sentinel_offsets {
                let check_len = cnt.min((len_big - off) as usize);
                let expected = make_region(off, check_len);
                let mut got = vec![0u8; check_len];
                rt.backend_mut()
                    .read_va(1, big_va + shift + off, &mut got)
                    .unwrap();
                assert_eq!(
                    got, expected,
                    ">16 GiB upward overlap mismatch at off={off} shift={shift}"
                );
            }

            // Downward overlap (dst = src - shift)
            rt.ze_command_list_reset(cl).unwrap();
            rt.ze_command_list_append_memory_fill(cl, big_va, &[0u8], len_big + 16384, None, &[])
                .unwrap();
            rt.ze_command_list_close(cl).unwrap();
            rt.ze_command_queue_execute_command_lists(q, &[cl], None)
                .unwrap();

            for &(off, cnt) in &sentinel_offsets {
                let data = make_region(off + shift, cnt);
                rt.backend_mut()
                    .write_va(1, big_va + off + shift, &data)
                    .unwrap();
            }

            rt.ze_command_list_reset(cl).unwrap();
            rt.ze_command_list_append_memory_copy(
                cl,
                big_va,
                big_va + shift,
                len_big,
                None,
                &[],
            )
            .unwrap();
            rt.ze_command_list_close(cl).unwrap();
            rt.ze_command_queue_execute_command_lists(q, &[cl], None)
                .unwrap();

            for &(off, cnt) in &sentinel_offsets {
                let check_len = cnt.min((len_big - off) as usize);
                let expected = make_region(off + shift, check_len);
                let mut got = vec![0u8; check_len];
                rt.backend_mut().read_va(1, big_va + off, &mut got).unwrap();
                assert_eq!(
                    got, expected,
                    ">16 GiB downward overlap mismatch at off={off} shift={shift}"
                );
            }
        }

        rt.ze_mem_free(ctx, big_va).unwrap();
        rt.ze_command_list_destroy(cl).unwrap();
        rt.ze_command_queue_destroy(q).unwrap();
        rt.ze_context_destroy(ctx).unwrap();
    }

    #[test]
    fn test_virtual_2gpu_d270_xelink_p2p_and_command_list_replay() {
        let mut backend = VirtualXeBackend::with_devices(vec![
            XeDeviceDescriptor::intel_d270_160gib(0),
            XeDeviceDescriptor::intel_xe3p_server_288gib(1),
        ]);
        assert_eq!(backend.device_va_bits(0), Some(XE_VA_BITS_57));
        assert_eq!(backend.device_va_bits(1), Some(XE_VA_BITS_57));

        let len_words = 4096usize; // 16 KiB across 4 x 4 KiB pages
        let len_bytes = (len_words * 4) as u64;
        let gpu0_src = backend.alloc_device(0, len_bytes, PAGE_4K).unwrap();
        let gpu0_rt = backend.alloc_device(0, len_bytes, PAGE_4K).unwrap();
        let gpu1_dst = backend.alloc_device(1, len_bytes, PAGE_4K).unwrap();
        let gpu1_scratch = backend.alloc_device(1, len_bytes, PAGE_4K).unwrap();

        // Write deterministic multi-page pattern on GPU 0 (160 GiB D270)
        let mut host_in = vec![0u8; len_bytes as usize];
        for i in 0..len_words {
            let v = (i as u32).wrapping_mul(0x9E37_79B9) ^ 0xA5A5_5A5A;
            host_in[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        backend.write_va(0, gpu0_src, &host_in).unwrap();

        // P2P copy GPU 0 -> GPU 1 (288 GiB Xe3P Server) over Xe-Link
        let flags = backend
            .p2p_copy_between_devices(1, gpu1_dst, 0, gpu0_src, len_bytes)
            .unwrap();
        assert_ne!(flags & ZE_DEVICE_P2P_PROPERTY_FLAG_XELINK, 0);
        assert_ne!(flags & ZE_DEVICE_P2P_PROPERTY_FLAG_ACCESS, 0);
        assert_ne!(flags & ZE_DEVICE_P2P_PROPERTY_FLAG_ATOMICS, 0);

        let mut got_gpu1 = vec![0u8; len_bytes as usize];
        backend.read_va(1, gpu1_dst, &mut got_gpu1).unwrap();
        assert_eq!(got_gpu1, host_in, "GPU0->GPU1 Xe-Link P2P mismatch");

        // Round-trip P2P copy GPU 1 -> GPU 0
        backend
            .p2p_copy_between_devices(0, gpu0_rt, 1, gpu1_dst, len_bytes)
            .unwrap();
        let mut got_gpu0 = vec![0u8; len_bytes as usize];
        backend.read_va(0, gpu0_rt, &mut got_gpu0).unwrap();
        assert_eq!(got_gpu0, host_in, "GPU1->GPU0 Xe-Link P2P round-trip mismatch");

        // Multi-command replay on GPU 1:
        // 1) Fill scratch with 0x55
        // 2) Launch gcl_step (2 LCG steps per iteration) in-place on gpu1_dst
        // 3) P2P copy updated gpu1_dst back to gpu0_rt
        let mut payload = [0u8; 16];
        payload[0..8].copy_from_slice(&gpu1_dst.to_le_bytes());
        payload[8..12].copy_from_slice(&(len_words as u32).to_le_bytes());
        payload[12..16].copy_from_slice(&2u32.to_le_bytes());

        let cmd_list = vec![
            RecordedCommand::MemoryFill {
                dst: gpu1_scratch,
                pattern: vec![0x55],
                size: 4096,
                signal_event: None,
                wait_events: Vec::new(),
            },
            RecordedCommand::LaunchKernel {
                kernel_name: "gcl_step".to_string(),
                group_size: [64, 1, 1],
                group_count: ZeGroupCount { group_count_x: (len_words as u32) / 64, group_count_y: 1, group_count_z: 1 },
                simd_size: 16,
                grf_count: 128,
                slm_size: 0,
                payload: payload.to_vec(),
                signal_event: None,
                wait_events: Vec::new(),
            },
            RecordedCommand::MemoryCopy {
                dst: gpu0_rt,
                src: gpu1_dst,
                size: len_bytes,
                signal_event: None,
                wait_events: Vec::new(),
            },
        ];

        let batches_before = backend.stats().batches_executed;
        let walkers_before = backend.stats().ccs_walkers_executed;
        let copies_before = backend.stats().bcs_copies_executed;

        let tokens = backend.replay_command_list(1, 0, &cmd_list, 3).unwrap();
        assert_eq!(tokens.len(), 3);
        assert!(tokens[0] < tokens[1] && tokens[1] < tokens[2]);
        assert_eq!(backend.stats().batches_executed - batches_before, 3);
        assert_eq!(backend.stats().ccs_walkers_executed - walkers_before, 3);
        assert_eq!(backend.stats().bcs_copies_executed - copies_before, 3);

        // Compute bit-exact reference after 3 iterations * 2 steps = 6 LCG steps
        let mut expected = host_in.clone();
        for i in 0..len_words {
            let mut x = u32::from_le_bytes(expected[i * 4..i * 4 + 4].try_into().unwrap());
            for _ in 0..6 {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223) ^ (i as u32);
            }
            expected[i * 4..i * 4 + 4].copy_from_slice(&x.to_le_bytes());
        }

        let mut got_after_replay = vec![0u8; len_bytes as usize];
        backend.read_va(0, gpu0_rt, &mut got_after_replay).unwrap();
        assert_eq!(
            got_after_replay, expected,
            "Multi-command replay + P2P copy output mismatch on GPU 0"
        );

        let mut got_scratch = vec![0u8; 4096];
        backend.read_va(1, gpu1_scratch, &mut got_scratch).unwrap();
        assert!(got_scratch.iter().all(|&b| b == 0x55));

        // Error checks: invalid device, unmapped VA, zero iterations
        assert_eq!(
            backend.p2p_copy_between_devices(9, gpu1_dst, 0, gpu0_src, 64),
            Err(ZeResult::ErrorInvalidArgument)
        );
        assert!(backend
            .p2p_copy_between_devices(1, 0xDEAD_BEEF_0000, 0, gpu0_src, 64)
            .is_err());
        assert_eq!(
            backend.replay_command_list(1, 0, &cmd_list, 0),
            Err(ZeResult::ErrorInvalidArgument)
        );
    }

    fn run_virtual_xe_multi_queue_event_sync_on_slot(
        rt: &mut LevelZeroRuntime<VirtualXeBackend>,
        drv: crate::level_zero::DriverHandle,
        dev: crate::level_zero::DeviceHandle,
        slot_idx: usize,
        expected_name_needle: &str,
        expected_va_bits: u8,
        seed: u32,
    ) {
        use crate::level_zero::{ZeEventDesc, ZeEventPoolDesc};

        let props = rt.ze_device_get_properties(dev).unwrap();
        assert!(
            props.name_str().contains(expected_name_needle),
            "slot {slot_idx} expected '{expected_name_needle}', got '{}'",
            props.name_str()
        );
        assert_eq!(rt.backend().device_va_bits(slot_idx), Some(expected_va_bits));

        let ctx = rt.ze_context_create(drv, &ZeContextDesc::default()).unwrap();
        let n_words = 512u32;
        let len_bytes = (n_words as u64) * 4;
        let steps_stage1 = 5u32;
        let steps_stage2 = 7u32;

        let d_buf = rt
            .ze_mem_alloc_device(ctx, &ZeDeviceMemAllocDesc::default(), len_bytes, PAGE_4K, dev)
            .unwrap();
        let h_buf = rt
            .ze_mem_alloc_host(ctx, &ZeHostMemAllocDesc::default(), len_bytes, PAGE_4K)
            .unwrap();

        let input: Vec<u32> = (0..n_words)
            .map(|i| i.wrapping_mul(0x9E37_79B9) ^ seed)
            .collect();
        let mut expected = input.clone();
        for (idx, x) in expected.iter_mut().enumerate() {
            for _ in 0..(steps_stage1 + steps_stage2) {
                *x = x.wrapping_mul(1664525).wrapping_add(1013904223) ^ (idx as u32);
            }
        }
        let mut raw_in = Vec::with_capacity(len_bytes as usize);
        for &w in &input {
            raw_in.extend_from_slice(&w.to_le_bytes());
        }
        rt.backend_mut().write_va(slot_idx, h_buf, &raw_in).unwrap();

        let zebin = build_gcl_step_zebin();
        let module = rt
            .ze_module_create(ctx, dev, ZeModuleFormat::Native, &zebin)
            .unwrap();
        let k_stage1 = rt.ze_kernel_create(module, "gcl_step").unwrap();
        rt.ze_kernel_set_group_size(k_stage1, 64, 1, 1).unwrap();
        rt.ze_kernel_set_argument_value(k_stage1, 0, &d_buf.to_le_bytes())
            .unwrap();
        rt.ze_kernel_set_argument_value(k_stage1, 1, &n_words.to_le_bytes())
            .unwrap();
        rt.ze_kernel_set_argument_value(k_stage1, 2, &steps_stage1.to_le_bytes())
            .unwrap();

        let k_stage2 = rt.ze_kernel_create(module, "gcl_step").unwrap();
        rt.ze_kernel_set_group_size(k_stage2, 64, 1, 1).unwrap();
        rt.ze_kernel_set_argument_value(k_stage2, 0, &d_buf.to_le_bytes())
            .unwrap();
        rt.ze_kernel_set_argument_value(k_stage2, 1, &n_words.to_le_bytes())
            .unwrap();
        rt.ze_kernel_set_argument_value(k_stage2, 2, &steps_stage2.to_le_bytes())
            .unwrap();

        let ev_pool = rt
            .ze_event_pool_create(
                ctx,
                &ZeEventPoolDesc {
                    count: 2,
                    ..ZeEventPoolDesc::default()
                },
            )
            .unwrap();
        let ev_stage1 = rt
            .ze_event_create(
                ev_pool,
                &ZeEventDesc {
                    index: 0,
                    ..ZeEventDesc::default()
                },
            )
            .unwrap();
        let ev_stage2 = rt
            .ze_event_create(
                ev_pool,
                &ZeEventDesc {
                    index: 1,
                    ..ZeEventDesc::default()
                },
            )
            .unwrap();

        assert_eq!(rt.ze_event_query_status(ev_stage1), Ok(ZeResult::NotReady));
        assert_eq!(rt.ze_event_query_status(ev_stage2), Ok(ZeResult::NotReady));
        assert_eq!(
            rt.ze_event_host_synchronize(ev_stage1, u64::MAX),
            Err(ZeResult::NotReady)
        );

        let q0 = rt
            .ze_command_queue_create(ctx, dev, &ZeCommandQueueDesc::default())
            .unwrap();
        let q1 = rt
            .ze_command_queue_create(ctx, dev, &ZeCommandQueueDesc::default())
            .unwrap();
        let cl0 = rt
            .ze_command_list_create(ctx, dev, &ZeCommandListDesc::default())
            .unwrap();
        let cl1 = rt
            .ze_command_list_create(ctx, dev, &ZeCommandListDesc::default())
            .unwrap();

        let groups = ZeGroupCount {
            group_count_x: n_words / 64,
            group_count_y: 1,
            group_count_z: 1,
        };

        // Queue 0: H2D copy -> barrier -> ZEBin stage 1 (5 steps) -> signal ev_stage1
        rt.ze_command_list_append_memory_copy(cl0, d_buf, h_buf, len_bytes, None, &[])
            .unwrap();
        rt.ze_command_list_append_barrier(cl0, None, &[]).unwrap();
        rt.ze_command_list_append_launch_kernel(cl0, k_stage1, groups, Some(ev_stage1), &[])
            .unwrap();
        rt.ze_command_list_append_signal_event(cl0, ev_stage1)
            .unwrap();
        rt.ze_command_list_close(cl0).unwrap();

        // Queue 1: wait ev_stage1 -> ZEBin stage 2 (7 steps) -> barrier -> D2H copy -> signal ev_stage2
        rt.ze_command_list_append_wait_on_events(cl1, &[ev_stage1])
            .unwrap();
        rt.ze_command_list_append_launch_kernel(cl1, k_stage2, groups, None, &[ev_stage1])
            .unwrap();
        rt.ze_command_list_append_barrier(cl1, None, &[]).unwrap();
        rt.ze_command_list_append_memory_copy(cl1, h_buf, d_buf, len_bytes, Some(ev_stage2), &[])
            .unwrap();
        rt.ze_command_list_close(cl1).unwrap();

        let walkers_before = rt.backend().stats().ccs_walkers_executed;
        let copies_before = rt.backend().stats().bcs_copies_executed;

        let fence0 = rt.ze_fence_create(q0, &ZeFenceDesc::default()).unwrap();
        let fence1 = rt.ze_fence_create(q1, &ZeFenceDesc::default()).unwrap();

        rt.ze_command_queue_execute_command_lists(q0, &[cl0], Some(fence0))
            .unwrap();
        rt.ze_fence_host_synchronize(fence0, u64::MAX).unwrap();
        rt.ze_command_queue_synchronize(q0, u64::MAX).unwrap();

        assert_eq!(rt.ze_event_query_status(ev_stage1), Ok(ZeResult::Success));
        rt.ze_event_host_synchronize(ev_stage1, u64::MAX).unwrap();
        assert_eq!(rt.ze_event_query_status(ev_stage2), Ok(ZeResult::NotReady));

        rt.ze_command_queue_execute_command_lists(q1, &[cl1], Some(fence1))
            .unwrap();
        rt.ze_fence_host_synchronize(fence1, u64::MAX).unwrap();
        rt.ze_command_queue_synchronize(q1, u64::MAX).unwrap();

        assert_eq!(rt.ze_event_query_status(ev_stage2), Ok(ZeResult::Success));
        rt.ze_event_host_synchronize(ev_stage2, u64::MAX).unwrap();

        let mut raw_out = vec![0u8; len_bytes as usize];
        rt.backend_mut()
            .read_va(slot_idx, h_buf, &mut raw_out)
            .unwrap();
        let got: Vec<u32> = raw_out
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
            .collect();
        assert_eq!(
            got, expected,
            "Multi-queue event sync + ZEBin dispatch mismatch on {expected_name_needle} (slot {slot_idx})"
        );

        let st = rt.backend().stats();
        assert_eq!(st.ccs_walkers_executed - walkers_before, 2);
        assert_eq!(st.bcs_copies_executed - copies_before, 2);
        assert_eq!(st.h2g_messages, st.g2h_responses);

        rt.ze_event_host_reset(ev_stage1).unwrap();
        assert_eq!(rt.ze_event_query_status(ev_stage1), Ok(ZeResult::NotReady));

        rt.ze_fence_destroy(fence1).unwrap();
        rt.ze_fence_destroy(fence0).unwrap();
        rt.ze_command_list_destroy(cl1).unwrap();
        rt.ze_command_list_destroy(cl0).unwrap();
        rt.ze_command_queue_destroy(q1).unwrap();
        rt.ze_command_queue_destroy(q0).unwrap();
        rt.ze_event_destroy(ev_stage2).unwrap();
        rt.ze_event_destroy(ev_stage1).unwrap();
        rt.ze_event_pool_destroy(ev_pool).unwrap();
        rt.ze_kernel_destroy(k_stage2).unwrap();
        rt.ze_kernel_destroy(k_stage1).unwrap();
        rt.ze_module_destroy(module).unwrap();
        rt.ze_mem_free(ctx, h_buf).unwrap();
        rt.ze_mem_free(ctx, d_buf).unwrap();
        rt.ze_context_destroy(ctx).unwrap();
    }

    #[test]
    fn test_virtual_xe_multi_queue_event_sync_and_kernel_dispatch() {
        let mut rt = LevelZeroRuntime::new(VirtualXeBackend::default());
        rt.ze_init(0).unwrap();
        let drv = rt.ze_driver_get().unwrap()[0];
        let devs = rt.ze_device_get(drv).unwrap();

        // Intel Xe3P D270 (160 GiB, 57-bit VA) at slot 0
        run_virtual_xe_multi_queue_event_sync_on_slot(
            &mut rt,
            drv,
            devs[0],
            0,
            "D270",
            XE_VA_BITS_57,
            0xD270_0001,
        );

        // Intel Arc B580 (Xe2 Battlemage, 12 GiB, 48-bit VA) at slot 4
        run_virtual_xe_multi_queue_event_sync_on_slot(
            &mut rt,
            drv,
            devs[4],
            4,
            "B580",
            XE_VA_BITS_48,
            0xB580_0002,
        );
    }

    fn build_algos_zebin() -> Vec<u8> {
        use crate::compute_algos::*;
        let ze_info = r#"
kernels:
  - name: gemm_f16_bf16_f32
    execution_env:
      grf_count: 128
      simd_size: 32
      slm_size: 0
      private_size: 0
      has_barriers: false
    payload_arguments:
      - arg_type: arg_bypointer
        arg_index: 0
        offset: 0
        size: 8
        addrmode: stateless
      - arg_type: arg_bypointer
        arg_index: 1
        offset: 8
        size: 8
        addrmode: stateless
      - arg_type: arg_bypointer
        arg_index: 2
        offset: 16
        size: 8
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 3
        offset: 24
        size: 4
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 4
        offset: 28
        size: 4
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 5
        offset: 32
        size: 4
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 6
        offset: 36
        size: 4
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 7
        offset: 40
        size: 4
        addrmode: stateless
  - name: blelloch_scan_u32
    execution_env:
      grf_count: 128
      simd_size: 32
      slm_size: 0
      private_size: 0
      has_barriers: true
    payload_arguments:
      - arg_type: arg_bypointer
        arg_index: 0
        offset: 0
        size: 8
        addrmode: stateless
      - arg_type: arg_bypointer
        arg_index: 1
        offset: 8
        size: 8
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 2
        offset: 16
        size: 4
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 3
        offset: 20
        size: 4
        addrmode: stateless
  - name: radix_sort_pass_u32
    execution_env:
      grf_count: 128
      simd_size: 32
      slm_size: 0
      private_size: 0
      has_barriers: true
    payload_arguments:
      - arg_type: arg_bypointer
        arg_index: 0
        offset: 0
        size: 8
        addrmode: stateless
      - arg_type: arg_bypointer
        arg_index: 1
        offset: 8
        size: 8
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 2
        offset: 16
        size: 4
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 3
        offset: 20
        size: 4
        addrmode: stateless
  - name: flash_attention_tile_f32
    execution_env:
      grf_count: 128
      simd_size: 32
      slm_size: 0
      private_size: 0
      has_barriers: true
    payload_arguments:
      - arg_type: arg_bypointer
        arg_index: 0
        offset: 0
        size: 8
        addrmode: stateless
      - arg_type: arg_bypointer
        arg_index: 1
        offset: 8
        size: 8
        addrmode: stateless
      - arg_type: arg_bypointer
        arg_index: 2
        offset: 16
        size: 8
        addrmode: stateless
      - arg_type: arg_bypointer
        arg_index: 3
        offset: 24
        size: 8
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 4
        offset: 32
        size: 4
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 5
        offset: 36
        size: 4
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 6
        offset: 40
        size: 4
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 7
        offset: 44
        size: 4
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 8
        offset: 48
        size: 4
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 9
        offset: 52
        size: 4
        addrmode: stateless
  - name: sha256_blocks
    execution_env:
      grf_count: 128
      simd_size: 32
      slm_size: 0
      private_size: 0
      has_barriers: false
    payload_arguments:
      - arg_type: arg_bypointer
        arg_index: 0
        offset: 0
        size: 8
        addrmode: stateless
      - arg_type: arg_bypointer
        arg_index: 1
        offset: 8
        size: 8
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 2
        offset: 16
        size: 4
        addrmode: stateless
      - arg_type: arg_byvalue
        arg_index: 3
        offset: 20
        size: 4
        addrmode: stateless
"#;
        ZeBinBuilder::new()
            .add_kernel(KERNEL_GEMM_F16_BF16_F32, vec![0x61; 64])
            .add_kernel(KERNEL_BLELLOCH_SCAN_U32, vec![0x61; 64])
            .add_kernel(KERNEL_RADIX_SORT_PASS_U32, vec![0x61; 64])
            .add_kernel(KERNEL_FLASH_ATTENTION_TILE_F32, vec![0x61; 64])
            .add_kernel(KERNEL_SHA256_BLOCKS, vec![0x61; 64])
            .ze_info(ze_info)
            .build()
    }

    #[test]
    fn test_virtual_xe_5_cross_vendor_algorithms_level_zero() {
        use crate::compute_algos::*;

        let mut rt = LevelZeroRuntime::new(VirtualXeBackend::default());
        rt.ze_init(0).unwrap();
        let drv = rt.ze_driver_get().unwrap()[0];
        let slot = 4usize; // Arc B580 (Xe2 Battlemage, XMX DPAS)
        let dev = rt.ze_device_get(drv).unwrap()[slot];
        let ctx = rt.ze_context_create(drv, &ZeContextDesc::default()).unwrap();
        let ddesc = ZeDeviceMemAllocDesc::default();
        let q = rt.ze_command_queue_create(ctx, dev, &ZeCommandQueueDesc::default()).unwrap();
        let cl = rt.ze_command_list_create(ctx, dev, &ZeCommandListDesc::default()).unwrap();
        let module = rt.ze_module_create(ctx, dev, ZeModuleFormat::Native, &build_algos_zebin()).unwrap();
        let g1 = ZeGroupCount { group_count_x: 1, group_count_y: 1, group_count_z: 1 };

        // 1. Tiled FP16/BF16 -> FP32 GEMM
        let (m, n, k) = (17usize, 19usize, 23usize);
        let a_f32: Vec<f32> = (0..m * k).map(|i| ((i % 13) as f32 - 6.0) * 0.25).collect();
        let b_f32: Vec<f32> = (0..k * n).map(|i| ((i % 11) as f32 - 5.0) * 0.25).collect();
        let k_gemm = rt.ze_kernel_create(module, KERNEL_GEMM_F16_BF16_F32).unwrap();
        rt.ze_kernel_set_group_size(k_gemm, 32, 1, 1).unwrap();
        for &mode in &[GEMM_MODE_FP16, GEMM_MODE_BF16] {
            let a_u16: Vec<u16> = a_f32.iter().map(|&v| if mode == GEMM_MODE_BF16 { f32_to_bf16(v) } else { f32_to_f16(v) }).collect();
            let b_u16: Vec<u16> = b_f32.iter().map(|&v| if mode == GEMM_MODE_BF16 { f32_to_bf16(v) } else { f32_to_f16(v) }).collect();
            let d_a = rt.ze_mem_alloc_device(ctx, &ddesc, (a_u16.len() * 2).max(4096) as u64, PAGE_4K, dev).unwrap();
            let d_b = rt.ze_mem_alloc_device(ctx, &ddesc, (b_u16.len() * 2).max(4096) as u64, PAGE_4K, dev).unwrap();
            let d_c = rt.ze_mem_alloc_device(ctx, &ddesc, (m * n * 4).max(4096) as u64, PAGE_4K, dev).unwrap();
            rt.backend_mut().write_va(slot, d_a, &a_u16.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()).unwrap();
            rt.backend_mut().write_va(slot, d_b, &b_u16.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()).unwrap();
            rt.ze_kernel_set_argument_value(k_gemm, 0, &d_c.to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_gemm, 1, &d_a.to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_gemm, 2, &d_b.to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_gemm, 3, &(m as u32).to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_gemm, 4, &(n as u32).to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_gemm, 5, &(k as u32).to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_gemm, 6, &mode.to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_gemm, 7, &8u32.to_le_bytes()).unwrap();
            rt.ze_command_list_reset(cl).unwrap();
            rt.ze_command_list_append_launch_kernel(cl, k_gemm, g1, None, &[]).unwrap();
            rt.ze_command_list_close(cl).unwrap();
            rt.ze_command_queue_execute_command_lists(q, &[cl], None).unwrap();
            let mut out = vec![0u8; m * n * 4];
            rt.backend_mut().read_va(slot, d_c, &mut out).unwrap();
            let got: Vec<f32> = out.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
            for i in 0..m {
                for j in 0..n {
                    let mut ref_v = 0.0f32;
                    for kk in 0..k {
                        let av = if mode == GEMM_MODE_BF16 { bf16_to_f32(a_u16[i * k + kk]) } else { f16_to_f32(a_u16[i * k + kk]) };
                        let bv = if mode == GEMM_MODE_BF16 { bf16_to_f32(b_u16[kk * n + j]) } else { f16_to_f32(b_u16[kk * n + j]) };
                        ref_v += av * bv;
                    }
                    assert!((got[i * n + j] - ref_v).abs() < 1e-4);
                }
            }
            rt.ze_mem_free(ctx, d_a).unwrap();
            rt.ze_mem_free(ctx, d_b).unwrap();
            rt.ze_mem_free(ctx, d_c).unwrap();
        }

        // 2. Blelloch Parallel Prefix-Scan
        let k_scan = rt.ze_kernel_create(module, KERNEL_BLELLOCH_SCAN_U32).unwrap();
        rt.ze_kernel_set_group_size(k_scan, 32, 1, 1).unwrap();
        let scan_in: Vec<u32> = (0..137u32).map(|i| (i * 7 + 3) % 29).collect();
        let d_in = rt.ze_mem_alloc_device(ctx, &ddesc, 4096, PAGE_4K, dev).unwrap();
        let d_out = rt.ze_mem_alloc_device(ctx, &ddesc, 4096, PAGE_4K, dev).unwrap();
        rt.backend_mut().write_va(slot, d_in, &scan_in.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()).unwrap();
        for &incl in &[0u32, 1u32] {
            rt.ze_kernel_set_argument_value(k_scan, 0, &d_out.to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_scan, 1, &d_in.to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_scan, 2, &(scan_in.len() as u32).to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_scan, 3, &incl.to_le_bytes()).unwrap();
            rt.ze_command_list_reset(cl).unwrap();
            rt.ze_command_list_append_launch_kernel(cl, k_scan, g1, None, &[]).unwrap();
            rt.ze_command_list_close(cl).unwrap();
            rt.ze_command_queue_execute_command_lists(q, &[cl], None).unwrap();
            let mut out = vec![0u8; scan_in.len() * 4];
            rt.backend_mut().read_va(slot, d_out, &mut out).unwrap();
            let got: Vec<u32> = out.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
            let mut sum = 0u32;
            let expected: Vec<u32> = scan_in.iter().map(|&x| {
                if incl != 0 { sum = sum.wrapping_add(x); sum } else { let r = sum; sum = sum.wrapping_add(x); r }
            }).collect();
            assert_eq!(got, expected);
        }

        // 3. 4-pass 8-bit Radix Sort
        let k_radix = rt.ze_kernel_create(module, KERNEL_RADIX_SORT_PASS_U32).unwrap();
        rt.ze_kernel_set_group_size(k_radix, 32, 1, 1).unwrap();
        let sort_in: Vec<u32> = (0..193u32).map(|i| i.wrapping_mul(0x9E37_79B9) ^ 0xA5A5_5A5A).collect();
        let mut sort_expected = sort_in.clone();
        sort_expected.sort_unstable();
        rt.backend_mut().write_va(slot, d_in, &sort_in.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()).unwrap();
        let (mut src_va, mut dst_va) = (d_in, d_out);
        for shift in [0u32, 8, 16, 24] {
            rt.ze_kernel_set_argument_value(k_radix, 0, &dst_va.to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_radix, 1, &src_va.to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_radix, 2, &(sort_in.len() as u32).to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_radix, 3, &shift.to_le_bytes()).unwrap();
            rt.ze_command_list_reset(cl).unwrap();
            rt.ze_command_list_append_launch_kernel(cl, k_radix, g1, None, &[]).unwrap();
            rt.ze_command_list_close(cl).unwrap();
            rt.ze_command_queue_execute_command_lists(q, &[cl], None).unwrap();
            core::mem::swap(&mut src_va, &mut dst_va);
        }
        let mut sort_out = vec![0u8; sort_in.len() * 4];
        rt.backend_mut().read_va(slot, src_va, &mut sort_out).unwrap();
        let got_sorted: Vec<u32> = sort_out.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
        assert_eq!(got_sorted, sort_expected);
        rt.ze_mem_free(ctx, d_in).unwrap();
        rt.ze_mem_free(ctx, d_out).unwrap();

        // 4. Online-Softmax FlashAttention Tile Kernel
        let k_fa = rt.ze_kernel_create(module, KERNEL_FLASH_ATTENTION_TILE_F32).unwrap();
        rt.ze_kernel_set_group_size(k_fa, 32, 1, 1).unwrap();
        let (seq_q, seq_kv, head_dim) = (12usize, 18usize, 8usize);
        let scale = 1.0f32 / (head_dim as f32).sqrt();
        let q_vec: Vec<f32> = (0..seq_q * head_dim).map(|i| ((i % 7) as f32 - 3.0) * 0.2).collect();
        let kv_k: Vec<f32> = (0..seq_kv * head_dim).map(|i| ((i % 9) as f32 - 4.0) * 0.15).collect();
        let kv_v: Vec<f32> = (0..seq_kv * head_dim).map(|i| ((i % 11) as f32 - 5.0) * 0.1).collect();
        let d_q = rt.ze_mem_alloc_device(ctx, &ddesc, 4096, PAGE_4K, dev).unwrap();
        let d_k = rt.ze_mem_alloc_device(ctx, &ddesc, 4096, PAGE_4K, dev).unwrap();
        let d_v = rt.ze_mem_alloc_device(ctx, &ddesc, 4096, PAGE_4K, dev).unwrap();
        let d_o = rt.ze_mem_alloc_device(ctx, &ddesc, 4096, PAGE_4K, dev).unwrap();
        rt.backend_mut().write_va(slot, d_q, &q_vec.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()).unwrap();
        rt.backend_mut().write_va(slot, d_k, &kv_k.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()).unwrap();
        rt.backend_mut().write_va(slot, d_v, &kv_v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()).unwrap();
        for &causal in &[0u32, 1u32] {
            rt.ze_kernel_set_argument_value(k_fa, 0, &d_o.to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_fa, 1, &d_q.to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_fa, 2, &d_k.to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_fa, 3, &d_v.to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_fa, 4, &(seq_q as u32).to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_fa, 5, &(seq_kv as u32).to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_fa, 6, &(head_dim as u32).to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_fa, 7, &scale.to_bits().to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_fa, 8, &5u32.to_le_bytes()).unwrap();
            rt.ze_kernel_set_argument_value(k_fa, 9, &causal.to_le_bytes()).unwrap();
            rt.ze_command_list_reset(cl).unwrap();
            rt.ze_command_list_append_launch_kernel(cl, k_fa, g1, None, &[]).unwrap();
            rt.ze_command_list_close(cl).unwrap();
            rt.ze_command_queue_execute_command_lists(q, &[cl], None).unwrap();
            let mut o_raw = vec![0u8; seq_q * head_dim * 4];
            rt.backend_mut().read_va(slot, d_o, &mut o_raw).unwrap();
            let got_o: Vec<f32> = o_raw.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
            for i in 0..seq_q {
                let mut scores = vec![f32::NEG_INFINITY; seq_kv];
                let mut mx = f32::NEG_INFINITY;
                for j in 0..seq_kv {
                    if causal != 0 && j > i { continue; }
                    let dot: f32 = (0..head_dim).map(|d| q_vec[i * head_dim + d] * kv_k[j * head_dim + d]).sum();
                    scores[j] = dot * scale;
                    mx = mx.max(scores[j]);
                }
                let exps: Vec<f32> = scores.iter().map(|&s| if s.is_finite() { (s - mx).exp() } else { 0.0 }).collect();
                let denom: f32 = exps.iter().sum();
                for d in 0..head_dim {
                    let ref_o: f32 = (0..seq_kv).map(|j| exps[j] * kv_v[j * head_dim + d]).sum::<f32>() / denom;
                    assert!((got_o[i * head_dim + d] - ref_o).abs() < 1e-5);
                }
            }
        }
        rt.ze_mem_free(ctx, d_q).unwrap();
        rt.ze_mem_free(ctx, d_k).unwrap();
        rt.ze_mem_free(ctx, d_v).unwrap();
        rt.ze_mem_free(ctx, d_o).unwrap();

        // 5. Parallel SHA-256 Block Hashing
        let k_sha = rt.ze_kernel_create(module, KERNEL_SHA256_BLOCKS).unwrap();
        rt.ze_kernel_set_group_size(k_sha, 32, 1, 1).unwrap();
        let mut blocks = Vec::new();
        blocks.extend_from_slice(&sha256_pad_single_block(b""));
        blocks.extend_from_slice(&sha256_pad_single_block(b"abc"));
        let d_sha_in = rt.ze_mem_alloc_device(ctx, &ddesc, 4096, PAGE_4K, dev).unwrap();
        let d_sha_out = rt.ze_mem_alloc_device(ctx, &ddesc, 4096, PAGE_4K, dev).unwrap();
        rt.backend_mut().write_va(slot, d_sha_in, &blocks).unwrap();
        rt.ze_kernel_set_argument_value(k_sha, 0, &d_sha_out.to_le_bytes()).unwrap();
        rt.ze_kernel_set_argument_value(k_sha, 1, &d_sha_in.to_le_bytes()).unwrap();
        rt.ze_kernel_set_argument_value(k_sha, 2, &2u32.to_le_bytes()).unwrap();
        rt.ze_kernel_set_argument_value(k_sha, 3, &0u32.to_le_bytes()).unwrap();
        rt.ze_command_list_reset(cl).unwrap();
        rt.ze_command_list_append_launch_kernel(cl, k_sha, g1, None, &[]).unwrap();
        rt.ze_command_list_close(cl).unwrap();
        rt.ze_command_queue_execute_command_lists(q, &[cl], None).unwrap();
        let mut digests = [0u8; 64];
        rt.backend_mut().read_va(slot, d_sha_out, &mut digests).unwrap();
        assert_eq!(&digests[0..32], &[
            0xe3, 0xb0, 0xc4, 0x42, 0x98, 0xfc, 0x1c, 0x14, 0x9a, 0xfb, 0xf4, 0xc8, 0x99, 0x6f, 0xb9, 0x24,
            0x27, 0xae, 0x41, 0xe4, 0x64, 0x9b, 0x93, 0x4c, 0xa4, 0x95, 0x99, 0x1b, 0x78, 0x52, 0xb8, 0x55,
        ]);
        assert_eq!(&digests[32..64], &[
            0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae, 0x22, 0x23,
            0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61, 0xf2, 0x00, 0x15, 0xad,
        ]);
        rt.ze_mem_free(ctx, d_sha_in).unwrap();
        rt.ze_mem_free(ctx, d_sha_out).unwrap();
        rt.ze_module_destroy(module).unwrap();
        rt.ze_command_list_destroy(cl).unwrap();
        rt.ze_command_queue_destroy(q).unwrap();
        rt.ze_context_destroy(ctx).unwrap();
    }
}
