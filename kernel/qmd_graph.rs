// SPDX-License-Identifier: GPL-2.0-only
//! Panic-free `no_std` QMDv3/CB0 graph node builder, DAG pushbuffer encoder,
//! and BAR0 telemetry decoder for `gcl_kmdf.sys`.
//!
//! Exclusively uses `.get()` / `.get_mut()` and checked/saturating arithmetic
//! so `rustc --cfg gcl_hardware -C panic=abort` emits zero panic symbols.

use crate::qmd_v3::{
    apply_qmd_prefetch, calc_smem_target_cfg, lmem_high_size, max_smem_bytes_for_boot0,
    sass_version_for_boot0, smem_cfg_for_bytes, unpack_regs,
};

const SUBCH_HOST: u32 = 0;
const SUBCH_COMPUTE: u32 = 1;
const GCL_CB_MAX_BYTES: u32 = 65_536;
pub const GCL_CB0_HDR_BYTES: u32 = 0x160;
pub const GCL_MAX_PARAM_BYTES: u32 = 4096;
pub const GCL_MAX_CB0_BYTES: u32 = (GCL_CB0_HDR_BYTES + GCL_MAX_PARAM_BYTES + 255) & !255;
pub const GCL_QMD_STRIDE_BYTES: u32 = 256;

pub const DAG_NEXT_MASK: u64 = 0xFFFF;
pub const DAG_SEM_SHIFT: u32 = 16;
pub const DAG_SEM_MASK: u64 = 0x1F;
pub const DAG_BANK_BIT: u64 = 1u64 << 21;
pub const DAG_NBRANCH_SHIFT: u32 = 22;
pub const DAG_NBRANCH_MASK: u64 = 0xF;
pub const DAG_FLAG_HEAD: u64 = 1u64 << 32;
pub const DAG_FLAG_TAIL_SEM: u64 = 1u64 << 33;
pub const DAG_FLAG_WAVE_JOIN: u64 = 1u64 << 34;
pub const DAG_FLAG_DEP_DECR: u64 = 1u64 << 35;
pub const DAG_DEP_CNT_SHIFT: u32 = 36;
pub const DAG_DEP_CNT_MASK: u64 = 0xFF;

#[inline]
const fn method_hdr(subch: u32, inc: u32, count: u32, byte_off: u32) -> u32 {
    ((inc & 0x7) << 29)
        | ((count & 0x1FFF) << 16)
        | ((subch & 0x7) << 13)
        | ((byte_off >> 2) & 0x1FFF)
}

#[inline]
const fn nz1(v: u32) -> u32 {
    if v != 0 { v } else { 1 }
}

#[inline]
fn set_u32(buf: &mut [u32], idx: usize, val: u32) {
    if let Some(slot) = buf.get_mut(idx) {
        *slot = val;
    }
}

#[inline]
fn get_u32(buf: &[u32], idx: usize) -> u32 {
    buf.get(idx).copied().unwrap_or(0)
}

#[inline]
fn get_u64(buf: &[u64], idx: usize) -> u64 {
    buf.get(idx).copied().unwrap_or(0)
}

struct PushWriter<'a> {
    buf: &'a mut [u32],
    nw: usize,
    overflow: bool,
}

impl<'a> PushWriter<'a> {
    #[inline]
    fn new(buf: &'a mut [u32]) -> Self {
        Self {
            buf,
            nw: 0,
            overflow: false,
        }
    }

    #[inline]
    fn push(&mut self, word: u32) {
        if let Some(slot) = self.buf.get_mut(self.nw) {
            *slot = word;
            self.nw = self.nw.saturating_add(1);
        } else {
            self.overflow = true;
        }
    }
}

/// Complete universal description of one QMDv3 launch node.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct QmdNodeSpec {
    pub block: [u32; 3],
    pub grid: [u32; 3],
    pub shared_bytes: u32,
    pub regs_packed: u32,
    pub lmem_bytes: u32,
    pub boot0: u32,
    pub cb0_va: u64,
    pub cb0_size: u32,
    pub qmd5: u32,
    pub code_va: u64,
    pub code_bytes: u32,
    pub is_last_batch: u32,
    pub dep_cnt: u32,
    pub dep_action: u32,
    pub next_qmd_va: u64,
    pub sem_va: u64,
    pub sem_val: u32,
    pub sem_release_wfi: u32,
    pub cb2_va: u64,
    pub cb2_bytes: u32,
    pub cb2_inv: u32,
    pub cb3_va: u64,
    pub cb3_bytes: u32,
    pub cb3_inv: u32,
    pub cb4_va: u64,
    pub cb4_bytes: u32,
    pub cb4_inv: u32,
    pub pad: u32,
}

const _: () = {
    assert!(core::mem::size_of::<QmdNodeSpec>() == 160);
};

/// Input parameters for assembling one graph node's `QmdNodeSpec`
/// (unified across `GclHwGraphBuild` and `GclHwGraphUpdate`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GclGraphNodeInput {
    pub block: [u32; 3],
    pub grid: [u32; 3],
    pub shared_bytes: u32,
    pub regs_packed: u32,
    pub lmem_bytes: u32,
    pub boot0: u32,
    pub cb0_va: u64,
    pub cb0_size: u32,
    pub node_idx: u32,
    pub code_va: u64,
    pub code_bytes: u32,
    pub is_dag: u32,
    pub first_rep2: u64,
    pub rep3: u64,
    pub base_va: u64,
    pub dag_sem_base: u64,
    pub wave_idx: u32,
    pub cb2_bytes: u32,
    pub cb2_va: u64,
    pub cb3_va: u64,
    pub cb3_bytes: u32,
    pub fallback_cb3_bytes: u32,
    pub fallback_cb3_va: u64,
    pub cb4_va: u64,
    pub cb4_bytes: u32,
    pub fallback_cb4_bytes: u32,
    pub fallback_cb4_va: u64,
}

const _: () = {
    assert!(core::mem::size_of::<GclGraphNodeInput>() == 168);
};

/// Byte-exact `#[repr(C)]` mirror of `GCL6_LAUNCH_EX` (`win/gcl_kmdf/gcl6_uapi.h`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GclLaunchEx {
    pub magic: u64,
    pub grid: [u32; 3],
    pub block: [u32; 3],
    pub shared_bytes: u32,
    pub regs: u32,
    pub lmem_bytes: u32,
    pub prog_id: u32,
    pub buf_count: u32,
    pub param_bytes: u32,
    pub buf_ids: [u32; 8],
    pub buf_offs: [u64; 8],
    pub params: [u8; 4096],
    pub rep: [u64; 4],
}

const _: () = {
    assert!(core::mem::size_of::<GclLaunchEx>() == 4280);
    assert!(core::mem::offset_of!(GclLaunchEx, params) == 152);
    assert!(core::mem::offset_of!(GclLaunchEx, rep) == 4248);
};

/// Byte-exact `#[repr(C)]` mirror of `GCL_BATCH_META` (`win/gcl_kmdf/gcl_hw.h`).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GclBatchMeta {
    pub code_va: u64,
    pub cb2_va: u64,
    pub cb2_bytes: u32,
    pub cb3_bytes: u32,
    pub cb3_va: u64,
    pub cb4_va: u64,
    pub cb4_bytes: u32,
    pub code_bytes: u32,
}

const _: () = {
    assert!(core::mem::size_of::<GclBatchMeta>() == 48);
    assert!(core::mem::offset_of!(GclBatchMeta, code_bytes) == 44);
};

/// Shared graph-level context passed once per 2 MiB staging chunk to `gcl_rs_graph_pack_chunk`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GclGraphPackCtx {
    pub first_rep2: u64,
    pub base_va: u64,
    pub dag_sem_base: u64,
    pub fallback_cb3_va: u64,
    pub fallback_cb4_va: u64,
    pub boot0: u32,
    pub is_dag: u32,
    pub fallback_cb3_bytes: u32,
    pub fallback_cb4_bytes: u32,
    pub total_count: u32,
    pub _pad: u32,
}

const _: () = {
    assert!(core::mem::size_of::<GclGraphPackCtx>() == 64);
};

/// Packs a contiguous slice of graph nodes (`items[start_idx..]`) into a 2 MiB staging
/// buffer (`stage_words`), writing each node's CB0 header + params + 64-word QMDv3 in
/// a single pass.
///
/// Returns `Some((next_idx, chunk_bytes, new_wave_idx))` on success, or `None` on
/// invalid node metadata (`code_va == 0`, bad `cb_size`, single node larger than
/// `stage_words`, or spec build error).
#[allow(clippy::too_many_arguments)]
pub fn pack_graph_chunk(
    ctx: &GclGraphPackCtx,
    items: &[GclLaunchEx],
    metas: &[GclBatchMeta],
    node_cb_off: &[u32],
    node_cb_size: &[u32],
    node_qmd_off: &[u32],
    start_idx: usize,
    mut wave_idx: u32,
    stage_words: &mut [u32],
) -> Option<(u32, u32, u32)> {
    let count = ctx.total_count as usize;
    if count == 0
        || items.len() < count
        || metas.len() < count
        || node_cb_off.len() < count
        || node_cb_size.len() < count
        || node_qmd_off.len() < count
        || start_idx > count
    {
        return None;
    }
    let stage_cap_bytes = stage_words.len().saturating_mul(4);
    let mut chunk_used_bytes = 0usize;
    let mut s = start_idx;
    let is_dag = ctx.is_dag != 0;

    while s < count {
        let item = items.get(s)?;
        let meta = metas.get(s)?;
        if meta.code_va == 0 {
            return None;
        }
        let cb_sz = get_u32(node_cb_size, s) as usize;
        if cb_sz < GCL_CB0_HDR_BYTES as usize
            || cb_sz > GCL_MAX_CB0_BYTES as usize
            || (cb_sz & 255) != 0
        {
            return None;
        }
        let need = cb_sz.checked_add(GCL_QMD_STRIDE_BYTES as usize)?;
        if need > stage_cap_bytes {
            return None;
        }
        if chunk_used_bytes.checked_add(need)? > stage_cap_bytes {
            break;
        }

        let va_cb = ctx.base_va.wrapping_add(get_u32(node_cb_off, s) as u64);
        let cb_word_start = chunk_used_bytes / 4;
        let cb_word_len = cb_sz / 4;
        let cb_word_end = cb_word_start.checked_add(cb_word_len)?;
        let cb_slice = stage_words.get_mut(cb_word_start..cb_word_end)?;
        if !fill_cb0_header(cb_slice, item.block, item.grid, va_cb) {
            return None;
        }
        let pbytes = item.param_bytes as usize;
        if pbytes > 0 && pbytes <= GCL_MAX_PARAM_BYTES as usize {
            let mut off = 0usize;
            let mut widx = (GCL_CB0_HDR_BYTES as usize) / 4;
            while off + 4 <= pbytes {
                let b0 = item.params.get(off).copied().unwrap_or(0);
                let b1 = item.params.get(off + 1).copied().unwrap_or(0);
                let b2 = item.params.get(off + 2).copied().unwrap_or(0);
                let b3 = item.params.get(off + 3).copied().unwrap_or(0);
                set_u32(cb_slice, widx, u32::from_le_bytes([b0, b1, b2, b3]));
                off += 4;
                widx += 1;
            }
            if off < pbytes {
                let mut tail = [0u8; 4];
                let mut t = 0usize;
                while off + t < pbytes && t < 4 {
                    tail[t] = item.params.get(off + t).copied().unwrap_or(0);
                    t += 1;
                }
                set_u32(cb_slice, widx, u32::from_le_bytes(tail));
            }
        }
        chunk_used_bytes = chunk_used_bytes.saturating_add(cb_sz);

        let qmd_word_start = chunk_used_bytes / 4;
        let qmd_word_end = qmd_word_start.checked_add(64)?;
        let node_in = GclGraphNodeInput {
            block: item.block,
            grid: item.grid,
            shared_bytes: item.shared_bytes,
            regs_packed: item.regs,
            lmem_bytes: item.lmem_bytes,
            boot0: ctx.boot0,
            cb0_va: va_cb,
            cb0_size: cb_sz as u32,
            node_idx: s as u32,
            code_va: meta.code_va,
            code_bytes: meta.code_bytes,
            is_dag: ctx.is_dag,
            first_rep2: ctx.first_rep2,
            rep3: item.rep[3],
            base_va: ctx.base_va,
            dag_sem_base: ctx.dag_sem_base,
            wave_idx,
            cb2_bytes: meta.cb2_bytes,
            cb2_va: meta.cb2_va,
            cb3_va: meta.cb3_va,
            cb3_bytes: meta.cb3_bytes,
            fallback_cb3_bytes: ctx.fallback_cb3_bytes,
            fallback_cb3_va: ctx.fallback_cb3_va,
            cb4_va: meta.cb4_va,
            cb4_bytes: meta.cb4_bytes,
            fallback_cb4_bytes: ctx.fallback_cb4_bytes,
            fallback_cb4_va: ctx.fallback_cb4_va,
        };
        let spec = build_graph_node_spec(&node_in, node_qmd_off)?;
        let qmd_slice = stage_words.get_mut(qmd_word_start..qmd_word_end)?;
        if !build_qmd_node(qmd_slice, &spec) {
            return None;
        }
        chunk_used_bytes = chunk_used_bytes.saturating_add(GCL_QMD_STRIDE_BYTES as usize);

        if is_dag && (item.rep[3] & DAG_FLAG_WAVE_JOIN) != 0 {
            wave_idx = wave_idx.wrapping_add(1);
        }
        s += 1;
    }

    Some((s as u32, chunk_used_bytes as u32, wave_idx))
}

/// Computes 256-byte-aligned CB0 and QMD offsets for each node in a graph.
///
/// Returns `Some(total_bytes)` on success, or `None` on empty input,
/// insufficient output slices, `param_bytes > 4096`, or `u32` overflow.
pub fn layout_graph_nodes(
    param_bytes: &[u32],
    out_cb_off: &mut [u32],
    out_cb_size: &mut [u32],
    out_qmd_off: &mut [u32],
) -> Option<u32> {
    let count = param_bytes.len();
    if count == 0
        || out_cb_off.len() < count
        || out_cb_size.len() < count
        || out_qmd_off.len() < count
    {
        return None;
    }
    let mut total_bytes = 0u32;
    let mut s = 0usize;
    while s < count {
        let pbytes = get_u32(param_bytes, s);
        if pbytes > GCL_MAX_PARAM_BYTES {
            return None;
        }
        let cb_sz = (GCL_CB0_HDR_BYTES + pbytes + 255) & !255;
        if cb_sz > GCL_MAX_CB0_BYTES {
            return None;
        }
        set_u32(out_cb_off, s, total_bytes);
        set_u32(out_cb_size, s, cb_sz);
        let qmd_off = total_bytes.checked_add(cb_sz)?;
        set_u32(out_qmd_off, s, qmd_off);
        total_bytes = qmd_off.checked_add(GCL_QMD_STRIDE_BYTES)?;
        s += 1;
    }
    Some(total_bytes)
}

/// Assembles a complete `QmdNodeSpec` for one graph node (linear or DAG).
pub fn build_graph_node_spec(
    input: &GclGraphNodeInput,
    node_qmd_off: &[u32],
) -> Option<QmdNodeSpec> {
    let count = node_qmd_off.len();
    let s = input.node_idx as usize;
    if count == 0 || s >= count || input.code_va == 0 {
        return None;
    }
    let is_dag = input.is_dag != 0;
    let is_last = s.saturating_add(1) == count;
    let qmd5 = if s == 0 && (input.first_rep2 & 1) == 0 {
        0x38u32 << 26
    } else {
        0x08u32 << 26
    };
    let dep_cnt = if is_dag {
        ((input.rep3 >> DAG_DEP_CNT_SHIFT) & DAG_DEP_CNT_MASK) as u32
    } else {
        0
    };

    let mut next_qmd_va = 0u64;
    let mut dep_action = 0u32;
    let mut sem_va = 0u64;
    let mut sem_val = 0u32;

    if is_dag {
        let next_idx = (input.rep3 & DAG_NEXT_MASK) as usize;
        if next_idx < count && next_idx != s {
            next_qmd_va = input
                .base_va
                .wrapping_add(get_u32(node_qmd_off, next_idx) as u64);
            dep_action = if (input.rep3 & DAG_FLAG_DEP_DECR) != 0 {
                4
            } else {
                1
            };
        }
        if !is_last && (input.rep3 & DAG_FLAG_TAIL_SEM) != 0 {
            let sem_slot = ((input.rep3 >> DAG_SEM_SHIFT) & DAG_SEM_MASK) as u32;
            sem_va = input
                .dag_sem_base
                .wrapping_add(((sem_slot & 15) as u64).wrapping_mul(16));
            sem_val = (input.wave_idx >> 1).wrapping_add(1);
        }
    } else if !is_last {
        next_qmd_va = input
            .base_va
            .wrapping_add(get_u32(node_qmd_off, s.saturating_add(1)) as u64);
        dep_action = 1;
    }

    let (cb2_va, cb2_bytes, cb2_inv) =
        if input.cb2_va != 0 && input.cb2_bytes > 0 && input.cb2_bytes <= GCL_CB_MAX_BYTES {
            (input.cb2_va, input.cb2_bytes, 1u32)
        } else {
            (0u64, 0u32, 0u32)
        };

    let (raw_cb3_va, raw_cb3_bytes) = if input.cb3_va != 0 && input.cb3_bytes != 0 {
        (input.cb3_va, input.cb3_bytes)
    } else {
        (input.fallback_cb3_va, input.fallback_cb3_bytes)
    };
    let (cb3_va, cb3_bytes, cb3_inv) =
        if raw_cb3_va != 0 && raw_cb3_bytes > 0 && raw_cb3_bytes <= GCL_CB_MAX_BYTES {
            (raw_cb3_va, raw_cb3_bytes, 1u32)
        } else {
            (0u64, 0u32, 0u32)
        };

    let (raw_cb4_va, raw_cb4_bytes) = if input.cb4_va != 0 && input.cb4_bytes != 0 {
        (input.cb4_va, input.cb4_bytes)
    } else {
        (input.fallback_cb4_va, input.fallback_cb4_bytes)
    };
    let (cb4_va, cb4_bytes, cb4_inv) =
        if raw_cb4_va != 0 && raw_cb4_bytes > 0 && raw_cb4_bytes <= GCL_CB_MAX_BYTES {
            (raw_cb4_va, raw_cb4_bytes, 1u32)
        } else {
            (0u64, 0u32, 0u32)
        };

    Some(QmdNodeSpec {
        block: input.block,
        grid: input.grid,
        shared_bytes: input.shared_bytes,
        regs_packed: input.regs_packed,
        lmem_bytes: input.lmem_bytes,
        boot0: input.boot0,
        cb0_va: input.cb0_va,
        cb0_size: input.cb0_size,
        qmd5,
        code_va: input.code_va,
        code_bytes: input.code_bytes,
        is_last_batch: u32::from(is_last),
        dep_cnt,
        dep_action,
        next_qmd_va,
        sem_va,
        sem_val,
        sem_release_wfi: 0,
        cb2_va,
        cb2_bytes,
        cb2_inv,
        cb3_va,
        cb3_bytes,
        cb3_inv,
        cb4_va,
        cb4_bytes,
        cb4_inv,
        pad: 0,
    })
}

/// Zeroes the entire `cb` slice and writes the standard CUDA CB0 header (`cb[0..17]`).
pub fn fill_cb0_header(cb: &mut [u32], block: [u32; 3], grid: [u32; 3], va_cb: u64) -> bool {
    let hdr_words = 0x160usize / 4;
    if cb.len() < hdr_words {
        return false;
    }
    let mut i = 0usize;
    while i < cb.len() {
        set_u32(cb, i, 0);
        i += 1;
    }
    set_u32(cb, 0, nz1(block[0]));
    set_u32(cb, 1, nz1(block[1]));
    set_u32(cb, 2, nz1(block[2]));
    set_u32(cb, 3, nz1(grid[0]));
    set_u32(cb, 4, nz1(grid[1]));
    set_u32(cb, 5, nz1(grid[2]));
    set_u32(cb, 6, 0xFE00_0000);
    set_u32(cb, 8, 0xFF00_0000);
    set_u32(cb, 10, 0x00FF_FDC0);
    set_u32(cb, 16, va_cb as u32);
    set_u32(cb, 17, (va_cb >> 32) as u32);
    true
}

/// Builds a complete 64-word QMDv3 descriptor in `qmd` from `spec`.
pub fn build_qmd_node(qmd: &mut [u32], spec: &QmdNodeSpec) -> bool {
    if qmd.len() < 64 {
        return false;
    }
    let mut i = 0usize;
    while i < 64 {
        set_u32(qmd, i, 0);
        i += 1;
    }

    let bx = nz1(spec.block[0]);
    let by = nz1(spec.block[1]);
    let bz = nz1(spec.block[2]);
    let gx = nz1(spec.grid[0]);
    let gy = nz1(spec.grid[1]);
    let gz = nz1(spec.grid[2]);

    let (regs, barriers, carve_hint) = unpack_regs(spec.regs_packed);
    let max_smem_cfg = smem_cfg_for_bytes(max_smem_bytes_for_boot0(spec.boot0));
    let smem_aligned = spec.shared_bytes.saturating_add(255) & !255;
    let lmem_aligned = lmem_high_size(spec.lmem_bytes);
    let smem_cfg = smem_cfg_for_bytes(smem_aligned);
    let target_smem_cfg =
        calc_smem_target_cfg(spec.boot0, smem_aligned, regs, spec.block[0], spec.block[1], spec.block[2], carve_hint);

    set_u32(qmd, 4, (1u32 << 6) | ((spec.dep_cnt & 0xFFFF) << 14));
    set_u32(qmd, 5, spec.qmd5);
    let qmd11 = (if spec.is_last_batch != 0 { 1u32 << 16 } else { 0 }) | (1u32 << 26);
    set_u32(qmd, 11, qmd11);
    set_u32(qmd, 12, gx);
    set_u32(qmd, 13, gy);
    set_u32(qmd, 14, gz);

    if spec.next_qmd_va != 0 && spec.dep_action != 0 {
        set_u32(qmd, 15, (spec.next_qmd_va >> 8) as u32);
        let qmd16 = if spec.dep_action == 4 {
            1u32 | (4u32 << 1)
        } else {
            1u32 | (1u32 << 1) | (1u32 << 4)
        };
        set_u32(qmd, 16, qmd16);
    }

    set_u32(
        qmd,
        17,
        (smem_aligned & 0x3_FFFF) | (smem_cfg << 18) | (max_smem_cfg << 25),
    );
    set_u32(qmd, 18, (3u32 << 4) | (bx << 16));
    set_u32(qmd, 19, by | (bz << 16));

    let mut qmd20 = 1u32 | (regs << 8) | (target_smem_cfg << 17);
    set_u32(qmd, 23, barriers << 27);

    if spec.sem_va != 0 {
        set_u32(qmd, 24, spec.sem_va as u32);
        let wfi_bit = if spec.sem_release_wfi != 0 {
            1u32 << 19
        } else {
            0
        };
        set_u32(
            qmd,
            25,
            ((spec.sem_va >> 32) as u32) | wfi_bit | (1u32 << 23) | (1u32 << 30),
        );
        set_u32(qmd, 26, spec.sem_val);
    }

    set_u32(qmd, 32, spec.cb0_va as u32);
    set_u32(
        qmd,
        33,
        ((spec.cb0_va >> 32) as u32) | (1u32 << 18) | ((spec.cb0_size / 16) << 19),
    );

    if spec.cb2_va != 0 && spec.cb2_bytes > 0 && spec.cb2_bytes <= GCL_CB_MAX_BYTES {
        let units = spec.cb2_bytes.saturating_add(15) / 16;
        let inv = if spec.cb2_inv != 0 { 1u32 << 18 } else { 0 };
        qmd20 |= 1u32 << 2;
        set_u32(qmd, 36, spec.cb2_va as u32);
        set_u32(qmd, 37, ((spec.cb2_va >> 32) as u32) | inv | (units << 19));
    }
    if spec.cb3_va != 0 && spec.cb3_bytes > 0 && spec.cb3_bytes <= GCL_CB_MAX_BYTES {
        let units = spec.cb3_bytes.saturating_add(15) / 16;
        let inv = if spec.cb3_inv != 0 { 1u32 << 18 } else { 0 };
        qmd20 |= 1u32 << 3;
        set_u32(qmd, 38, spec.cb3_va as u32);
        set_u32(qmd, 39, ((spec.cb3_va >> 32) as u32) | inv | (units << 19));
    }
    if spec.cb4_va != 0 && spec.cb4_bytes > 0 && spec.cb4_bytes <= GCL_CB_MAX_BYTES {
        let units = spec.cb4_bytes.saturating_add(15) / 16;
        let inv = if spec.cb4_inv != 0 { 1u32 << 18 } else { 0 };
        qmd20 |= 1u32 << 4;
        set_u32(qmd, 40, spec.cb4_va as u32);
        set_u32(qmd, 41, ((spec.cb4_va >> 32) as u32) | inv | (units << 19));
    }

    set_u32(qmd, 20, qmd20);
    set_u32(qmd, 48, spec.code_va as u32);
    set_u32(qmd, 49, (spec.code_va >> 32) as u32);
    set_u32(qmd, 50, lmem_aligned & 0x00FF_FFFF);
    set_u32(qmd, 51, sass_version_for_boot0(spec.boot0) << 24);
    apply_qmd_prefetch(qmd, spec.code_va, spec.code_bytes);
    true
}

/// Compact input for in-place `fastQmd0` patching in `GclExecutePendingKernel`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct QmdFastPatchSpec {
    pub block: [u32; 3],
    pub grid: [u32; 3],
    pub shared_bytes: u32,
    pub regs_packed: u32,
    pub lmem_bytes: u32,
    pub boot0: u32,
    pub qmd5: u32,
    pub tag: u32,
    pub cb3_va: u64,
    pub cb3_bytes: u32,
    pub cb4_bytes: u32,
    pub cb4_va: u64,
}

const _: () = {
    assert!(core::mem::size_of::<QmdFastPatchSpec>() == 72);
    assert!(core::mem::align_of::<QmdFastPatchSpec>() == 8);
};

/// Patches QMDv3 slot 0 in-place for `GclExecutePendingKernel`'s `fastQmd0` path.
///
/// Updates words `[5, 12..=14, 17..=20, 23, 26, 50]` (plus `38..=39` if CB3 is
/// active and `40..=41` if CB4 is active), leaving all other QMD words intact.
pub fn patch_qmd_fast0(qmd: &mut [u32], spec: &QmdFastPatchSpec) -> bool {
    if qmd.len() < 51 {
        return false;
    }
    let bx = nz1(spec.block[0]);
    let by = nz1(spec.block[1]);
    let bz = nz1(spec.block[2]);
    let gx = nz1(spec.grid[0]);
    let gy = nz1(spec.grid[1]);
    let gz = nz1(spec.grid[2]);

    let (regs, barriers, carve_hint) = unpack_regs(spec.regs_packed);
    let max_smem_cfg = smem_cfg_for_bytes(max_smem_bytes_for_boot0(spec.boot0));
    let smem_aligned = spec.shared_bytes.saturating_add(255) & !255;
    let lmem_aligned = lmem_high_size(spec.lmem_bytes);
    let smem_cfg = smem_cfg_for_bytes(smem_aligned);
    let target_smem_cfg = calc_smem_target_cfg(
        spec.boot0,
        smem_aligned,
        regs,
        spec.block[0],
        spec.block[1],
        spec.block[2],
        carve_hint,
    );

    set_u32(qmd, 23, barriers << 27);
    set_u32(qmd, 5, spec.qmd5);
    set_u32(qmd, 12, gx);
    set_u32(qmd, 13, gy);
    set_u32(qmd, 14, gz);
    set_u32(
        qmd,
        17,
        (smem_aligned & 0x3_FFFF) | (smem_cfg << 18) | (max_smem_cfg << 25),
    );
    set_u32(qmd, 18, (3u32 << 4) | (bx << 16));
    set_u32(qmd, 19, by | (bz << 16));
    let mut qmd20 = 1u32 | (regs << 8) | (target_smem_cfg << 17);
    set_u32(qmd, 50, lmem_aligned & 0x00FF_FFFF);
    set_u32(qmd, 26, spec.tag);

    if spec.cb3_bytes > 0 && spec.cb3_bytes <= GCL_CB_MAX_BYTES {
        let c3_units = spec.cb3_bytes.saturating_add(15) / 16;
        qmd20 |= 1u32 << 3;
        set_u32(qmd, 38, spec.cb3_va as u32);
        set_u32(
            qmd,
            39,
            ((spec.cb3_va >> 32) as u32) | (1u32 << 18) | (c3_units << 19),
        );
    }
    if spec.cb4_bytes > 0 && spec.cb4_bytes <= GCL_CB_MAX_BYTES {
        let c4_units = spec.cb4_bytes.saturating_add(15) / 16;
        qmd20 |= 1u32 << 4;
        set_u32(qmd, 40, spec.cb4_va as u32);
        set_u32(
            qmd,
            41,
            ((spec.cb4_va >> 32) as u32) | (1u32 << 18) | (c4_units << 19),
        );
    }
    set_u32(qmd, 20, qmd20);
    true
}

/// Patches the persistent CB0 and QMDv3 slot in-place for `GclHwFastLaunch`.
pub fn patch_fast_launch(
    cb: &mut [u32],
    qmd: &mut [u32],
    block: [u32; 3],
    grid: [u32; 3],
    va_cb: u64,
    boot0: u32,
    regs_packed: u32,
    cb3_bytes: u32,
    cb4_bytes: u32,
    tag: u32,
) -> bool {
    if cb.len() < 18 || qmd.len() < 27 {
        return false;
    }
    let bx = nz1(block[0]);
    let by = nz1(block[1]);
    let bz = nz1(block[2]);
    let gx = nz1(grid[0]);
    let gy = nz1(grid[1]);
    let gz = nz1(grid[2]);
    let (regs, barriers, _) = unpack_regs(regs_packed);

    if get_u32(cb, 0) != bx || get_u32(cb, 1) != by || get_u32(cb, 2) != bz {
        set_u32(cb, 0, bx);
        set_u32(cb, 1, by);
        set_u32(cb, 2, bz);
        set_u32(qmd, 18, (3u32 << 4) | (bx << 16));
        set_u32(qmd, 19, by | (bz << 16));
    }
    if get_u32(cb, 3) != gx || get_u32(cb, 4) != gy || get_u32(cb, 5) != gz {
        set_u32(cb, 3, gx);
        set_u32(cb, 4, gy);
        set_u32(cb, 5, gz);
        set_u32(qmd, 12, gx);
        set_u32(qmd, 13, gy);
        set_u32(qmd, 14, gz);
    }
    let va_lo = va_cb as u32;
    let va_hi = (va_cb >> 32) as u32;
    if get_u32(cb, 16) != va_lo || get_u32(cb, 17) != va_hi {
        set_u32(cb, 16, va_lo);
        set_u32(cb, 17, va_hi);
    }
    set_u32(qmd, 5, 0);
    set_u32(
        qmd,
        17,
        (1u32 << 18) | (smem_cfg_for_bytes(max_smem_bytes_for_boot0(boot0)) << 25),
    );
    set_u32(qmd, 23, barriers << 27);
    let qmd20 = 1u32
        | (regs << 8)
        | (1u32 << 17)
        | (if cb3_bytes != 0 { 1u32 << 3 } else { 0 })
        | (if cb4_bytes != 0 { 1u32 << 4 } else { 0 });
    set_u32(qmd, 20, qmd20);
    set_u32(qmd, 26, tag);
    true
}

/// Scans DAG descriptors to compute used semaphore mask and pushbuffer sizing.
///
/// Returns `Some((used_sem_mask, push_words, push_bytes))` for a valid DAG,
/// or `None` when the caller should fall back to sequential execution.
pub fn scan_dag_header(
    rep3: &[u64],
    emit_state: bool,
    has_lmem: bool,
    has_tex: bool,
    tex_gen: u32,
    max_chunk_bytes: u32,
) -> Option<(u32, u32, u32)> {
    let count = rep3.len();
    if count < 2 {
        return None;
    }
    let hdr_words: u32 = if emit_state {
        8u32.saturating_add(if has_lmem { 7 } else { 0 })
            .saturating_add(if has_tex {
                if tex_gen != 0 { 12 } else { 8 }
            } else {
                0
            })
    } else {
        0
    };
    let mut num_heads = 0u32;
    let mut num_joins = 0u32;
    let mut dep_reset_nodes = 0u32;
    let mut used_sem_mask = 0u32;

    let mut s = 0usize;
    while s < count {
        let d = get_u64(rep3, s);
        if (d & DAG_FLAG_HEAD) != 0 {
            num_heads = num_heads.saturating_add(1);
        }
        if ((d >> DAG_DEP_CNT_SHIFT) & DAG_DEP_CNT_MASK) > 0 {
            dep_reset_nodes = dep_reset_nodes.saturating_add(1);
        }
        if s.saturating_add(1) < count && (d & DAG_FLAG_TAIL_SEM) != 0 {
            let sem_slot = ((d >> DAG_SEM_SHIFT) & DAG_SEM_MASK) as u32;
            used_sem_mask |= 1u32 << (sem_slot & 15);
        }
        if (d & DAG_FLAG_WAVE_JOIN) != 0 {
            let bank_base = if (d & DAG_BANK_BIT) != 0 { 8u32 } else { 0u32 };
            let nb = ((d >> DAG_NBRANCH_SHIFT) & DAG_NBRANCH_MASK) as u32;
            if nb > 8 {
                return None;
            }
            let mut b = 0u32;
            while b < nb && b < 8 {
                used_sem_mask |= 1u32 << (bank_base.wrapping_add(b) & 15);
                b += 1;
            }
            num_joins = num_joins.saturating_add(nb);
        }
        s += 1;
    }

    if num_heads == 0 {
        return None;
    }
    let num_used_sems = used_sem_mask.count_ones();
    let push_words = hdr_words
        .saturating_add(4u32.saturating_mul(dep_reset_nodes))
        .saturating_add(6u32.saturating_mul(num_used_sems))
        .saturating_add(4u32.saturating_mul(num_heads))
        .saturating_add(6u32.saturating_mul(num_joins));
    let push_bytes = push_words.saturating_mul(4).saturating_add(255) & !255;
    if push_bytes.saturating_add(256) > max_chunk_bytes {
        return None;
    }
    Some((used_sem_mask, push_words, push_bytes))
}

/// Emits the complete DAG pushbuffer (`GclHwGraphBuild` lines 4477–4575) with explicit `MAX_SM_COUNT`.
///
/// Returns `Some((words_written, lmem_patch_off))` or `None` on overflow.
#[allow(clippy::too_many_arguments)]
pub fn emit_dag_pushbuf_ex(
    out: &mut [u32],
    rep3: &[u64],
    node_qmd_off: &[u32],
    base_va: u64,
    dag_sem_base: u64,
    used_sem_mask: u32,
    emit_state: bool,
    compute_class: u32,
    lmem_va: u64,
    lmem_per_tpc: u64,
    lmem_max_sm_count: u32,
    has_tex: bool,
    tex_gen: u32,
    tsc_va: u64,
    tic_va: u64,
) -> Option<(u32, u32)> {
    let count = rep3.len();
    if count != node_qmd_off.len() {
        return None;
    }
    let mut w = PushWriter::new(out);
    let mut lmem_patch_off = 0u32;

    if emit_state {
        let cls = if compute_class != 0 {
            compute_class
        } else {
            0xC7C0
        };
        w.push(method_hdr(SUBCH_COMPUTE, 1, 1, 0x000));
        w.push(cls);
        w.push(method_hdr(SUBCH_COMPUTE, 1, 2, 0x2A0));
        w.push(0);
        w.push(0xFE00_0000);
        w.push(method_hdr(SUBCH_COMPUTE, 1, 2, 0x7B0));
        w.push(0);
        w.push(0xFF00_0000);
        if lmem_va != 0 {
            let sm_cnt = if lmem_max_sm_count != 0 {
                lmem_max_sm_count & 0x1FF
            } else {
                0xFF
            };
            lmem_patch_off = w.nw as u32;
            w.push(method_hdr(SUBCH_COMPUTE, 1, 2, 0x790));
            w.push(((lmem_va >> 32) as u32) & 0x1_FFFF);
            w.push(lmem_va as u32);
            w.push(method_hdr(SUBCH_COMPUTE, 1, 3, 0x2E4));
            w.push(((lmem_per_tpc >> 32) as u32) & 0xFF);
            w.push(lmem_per_tpc as u32);
            w.push(sm_cnt);
        }
        if has_tex {
            w.push(method_hdr(SUBCH_COMPUTE, 1, 3, 0x155C));
            w.push((tsc_va >> 32) as u32);
            w.push(tsc_va as u32);
            w.push(255);
            w.push(method_hdr(SUBCH_COMPUTE, 1, 3, 0x1574));
            w.push((tic_va >> 32) as u32);
            w.push(tic_va as u32);
            w.push(1023);
            if tex_gen != 0 {
                w.push(method_hdr(SUBCH_COMPUTE, 1, 1, 0x0244));
                w.push(0);
                w.push(method_hdr(SUBCH_COMPUTE, 1, 1, 0x1424));
                w.push(0);
            }
        }
    }

    // Zero all used DAG semaphores in L2-local VRAM before wave 0.
    let mut sb = 0u32;
    while sb < 16 {
        if (used_sem_mask & (1u32 << sb)) != 0 {
            let va_sem = dag_sem_base.wrapping_add((sb as u64).wrapping_mul(16));
            w.push(method_hdr(SUBCH_HOST, 1, 5, 0x5C));
            w.push(va_sem as u32);
            w.push(((va_sem >> 32) as u32) & 0xFF);
            w.push(0);
            w.push(0);
            w.push(0x0000_0001);
        }
        sb += 1;
    }

    let mut last_dep_prelaunch = u32::MAX;
    let mut pb_wave_idx = 0u32;
    let mut s = 0usize;
    while s < count {
        let d = get_u64(rep3, s);
        if (d & DAG_FLAG_HEAD) != 0 {
            let mut j = s;
            while j < count {
                let dj = get_u64(rep3, j);
                if (dj & DAG_FLAG_DEP_DECR) != 0 {
                    let tgt = (dj & DAG_NEXT_MASK) as usize;
                    if tgt < count && (tgt as u32) != last_dep_prelaunch {
                        let tva = base_va.wrapping_add(get_u32(node_qmd_off, tgt) as u64);
                        w.push(method_hdr(SUBCH_COMPUTE, 1, 1, 0x2B4));
                        w.push((tva >> 8) as u32);
                        w.push(method_hdr(SUBCH_COMPUTE, 1, 1, 0x2C0));
                        w.push(3);
                        last_dep_prelaunch = tgt as u32;
                    }
                    break;
                }
                if (dj & DAG_FLAG_WAVE_JOIN) != 0 {
                    break;
                }
                j += 1;
            }
            let qva = base_va.wrapping_add(get_u32(node_qmd_off, s) as u64);
            w.push(method_hdr(SUBCH_COMPUTE, 1, 1, 0x2B4));
            w.push((qva >> 8) as u32);
            w.push(method_hdr(SUBCH_COMPUTE, 1, 1, 0x2C0));
            w.push(3);
        }
        if (d & DAG_FLAG_WAVE_JOIN) != 0 {
            let bank_base = if (d & DAG_BANK_BIT) != 0 { 8u32 } else { 0u32 };
            let nb = ((d >> DAG_NBRANCH_SHIFT) & DAG_NBRANCH_MASK) as u32;
            let wave_val = (pb_wave_idx >> 1).wrapping_add(1);
            let mut b = 0u32;
            while b < nb && b < 8 {
                let va_sem = dag_sem_base
                    .wrapping_add((bank_base.wrapping_add(b) as u64).wrapping_mul(16));
                w.push(method_hdr(SUBCH_HOST, 1, 5, 0x5C));
                w.push(va_sem as u32);
                w.push(((va_sem >> 32) as u32) & 0xFF);
                w.push(wave_val);
                w.push(0);
                w.push(0x0000_0003);
                b += 1;
            }
            pb_wave_idx = pb_wave_idx.wrapping_add(1);
        }
        s += 1;
    }

    if w.overflow {
        None
    } else {
        Some((w.nw as u32, lmem_patch_off))
    }
}

/// Emits the complete DAG pushbuffer (`GclHwGraphBuild` lines 4477–4575) with default `MAX_SM_COUNT = 0xFF`.
#[allow(dead_code, clippy::too_many_arguments)]
pub fn emit_dag_pushbuf(
    out: &mut [u32],
    rep3: &[u64],
    node_qmd_off: &[u32],
    base_va: u64,
    dag_sem_base: u64,
    used_sem_mask: u32,
    emit_state: bool,
    compute_class: u32,
    lmem_va: u64,
    lmem_per_tpc: u64,
    has_tex: bool,
    tex_gen: u32,
    tsc_va: u64,
    tic_va: u64,
) -> Option<(u32, u32)> {
    emit_dag_pushbuf_ex(
        out,
        rep3,
        node_qmd_off,
        base_va,
        dag_sem_base,
        used_sem_mask,
        emit_state,
        compute_class,
        lmem_va,
        lmem_per_tpc,
        0,
        has_tex,
        tex_gen,
        tsc_va,
        tic_va,
    )
}

/// Decodes raw BAR0 telemetry registers into the 6-`u64` ioctl reply array.
#[allow(clippy::too_many_arguments)]
pub fn decode_telemetry(
    raw_tsens: u32,
    raw_t0: u32,
    pwm_div: u32,
    pwm_act: u32,
    raw_gpc_pll: u32,
    raw_mpll: u32,
    raw_pgraph: u32,
    pending: bool,
    boost_word: u32,
    vm_word44: u32,
    out: &mut [u64; 6],
) {
    let temp_c = if (raw_tsens & 0x2000_0000) != 0 {
        (raw_tsens & 0x0001_FFF8) >> 8
    } else {
        let t0 = raw_t0 & 0xFF;
        if t0 > 0 && t0 < 125 { t0 } else { 0 }
    };

    let pd = pwm_div & 0xFFFF;
    let pa = pwm_act & 0xFFFF;
    let fan_pct = if pd > 0 && pa <= pd {
        pa.saturating_mul(100) / pd
    } else {
        0
    };

    let gpc_mhz = decode_pll_mhz(raw_gpc_pll, 200, 3500, true);
    let mem_mhz = decode_pll_mhz(raw_mpll, 400, 15000, false);

    let (gpu_util, mem_util) = if raw_pgraph != 0 {
        (100u32, 75u32)
    } else if pending {
        (50u32, 25u32)
    } else {
        (0u32, 0u32)
    };
    let thermal_add = if temp_c > 40 {
        temp_c.saturating_sub(40).saturating_mul(1500)
    } else {
        0
    };
    let power_mw = 30_000u32
        .saturating_add(gpu_util.saturating_mul(2500))
        .saturating_add(thermal_add);

    out[0] = ((temp_c & 0xFFFF) as u64)
        | (((fan_pct & 0xFFFF) as u64) << 16)
        | ((boost_word as u64) << 32);
    out[1] = (gpc_mhz as u64) | ((mem_mhz as u64) << 32);
    out[2] = (gpu_util as u64) | ((mem_util as u64) << 32);
    out[3] = power_mw as u64;
    out[4] = (raw_tsens as u64) | ((raw_gpc_pll as u64) << 32);
    out[5] = (raw_pgraph as u64) | ((vm_word44 as u64) << 32);
}

#[inline]
const fn decode_pll_mhz(coeff: u32, min_mhz: u32, max_mhz: u32, skip_864: bool) -> u32 {
    let mdiv = coeff & 0xFF;
    let ndiv = (coeff >> 8) & 0xFF;
    let mut pldiv = (coeff >> 16) & 0x3F;
    if pldiv == 0 {
        pldiv = 1;
    }
    if mdiv > 0 && ndiv >= 10 {
        let denom = mdiv * pldiv;
        if denom > 0 {
            let mhz = (27 * ndiv) / denom;
            if mhz >= min_mhz && mhz <= max_mhz && (!skip_864 || mhz != 864) {
                return mhz;
            }
        }
    }
    0
}

/// Emits a 6-word Host `SEM_EXECUTE` command (`0x5c`) into `out`.
pub fn emit_sem_execute(out: &mut [u32], va: u64, payload: u32, flags: u32) -> u32 {
    if out.len() < 6 {
        return 0;
    }
    set_u32(out, 0, method_hdr(SUBCH_HOST, 1, 5, 0x5C));
    set_u32(out, 1, va as u32);
    set_u32(out, 2, ((va >> 32) as u32) & 0xFF);
    set_u32(out, 3, payload);
    set_u32(out, 4, 0);
    set_u32(out, 5, flags);
    6
}

/// Patches the LMEM base, per-TPC size, and `MAX_SM_COUNT` words inside a cached DAG pushbuffer.
pub fn patch_dag_lmem_ex(
    pb: &mut [u32],
    push_words: u32,
    patch_off: u32,
    lmem_va: u64,
    lmem_per_tpc: u64,
    lmem_max_sm_count: u32,
) -> bool {
    if patch_off == 0 || lmem_va == 0 {
        return false;
    }
    let Some(end) = patch_off.checked_add(7) else {
        return false;
    };
    if end > push_words || (end as usize) > pb.len() {
        return false;
    }
    let sm_cnt = if lmem_max_sm_count != 0 {
        lmem_max_sm_count & 0x1FF
    } else {
        0xFF
    };
    let base = patch_off as usize;
    set_u32(pb, base.saturating_add(1), ((lmem_va >> 32) as u32) & 0x1_FFFF);
    set_u32(pb, base.saturating_add(2), lmem_va as u32);
    set_u32(pb, base.saturating_add(4), ((lmem_per_tpc >> 32) as u32) & 0xFF);
    set_u32(pb, base.saturating_add(5), lmem_per_tpc as u32);
    set_u32(pb, base.saturating_add(6), sm_cnt);
    true
}

/// Patches the LMEM base/per-TPC words inside a cached DAG pushbuffer (`gcl_hw.c:4952-4961`).
#[allow(dead_code)]
pub fn patch_dag_lmem(
    pb: &mut [u32],
    push_words: u32,
    patch_off: u32,
    lmem_va: u64,
    lmem_per_tpc: u64,
) -> bool {
    patch_dag_lmem_ex(pb, push_words, patch_off, lmem_va, lmem_per_tpc, 0)
}

/// Finds a contiguous run of `need_bits` clear bits starting at `hint` (wrapping once to 0).
#[inline]
fn bitmap_is_clear(bits: &[u32], bit_idx: u32) -> bool {
    let w = (bit_idx / 32) as usize;
    let b = bit_idx & 31;
    match bits.get(w) {
        Some(&word) => (word & (1u32 << b)) == 0,
        None => false,
    }
}

fn find_clear_run(bits: &[u32], total_bits: u32, need_bits: u32, start_bit: u32) -> Option<u32> {
    if need_bits == 0 || need_bits > total_bits || start_bit >= total_bits {
        return None;
    }
    let limit = total_bits - need_bits;
    let mut i = start_bit;
    while i <= limit {
        let mut run = 0u32;
        while run < need_bits && bitmap_is_clear(bits, i.saturating_add(run)) {
            run += 1;
        }
        if run == need_bits {
            return Some(i);
        }
        i = i.saturating_add(run).saturating_add(1);
    }
    None
}

/// Finds a 256-byte-aligned free chunk in the GraphArena bitmap (`GclGraphFindSpace`).
pub fn graph_bitmap_find(
    bits: &[u32],
    arena_bytes: u32,
    used_bytes: u32,
    hint: u32,
    bytes: u32,
) -> Option<u32> {
    if arena_bytes == 0 || bytes == 0 || (bytes & 255) != 0 {
        return None;
    }
    let avail = arena_bytes.checked_sub(used_bytes)?;
    if bytes > avail {
        return None;
    }
    let total_bits = arena_bytes / 256;
    let need_bits = bytes / 256;
    let max_words = bits.len() as u32;
    if total_bits > max_words.saturating_mul(32) {
        return None;
    }
    let start = if hint < total_bits { hint } else { 0 };
    let idx = find_clear_run(bits, total_bits, need_bits, start)
        .or_else(|| if start != 0 { find_clear_run(bits, total_bits, need_bits, 0) } else { None })?;
    Some(idx.saturating_mul(256))
}

/// Marks `[off, off + bytes)` allocated in the GraphArena bitmap (`GclGraphCommitSpace`).
pub fn graph_bitmap_commit(
    bits: &mut [u32],
    arena_bytes: u32,
    used_bytes: &mut u32,
    hint: &mut u32,
    off: u32,
    bytes: u32,
) {
    if arena_bytes == 0 || bytes == 0 || (off & 255) != 0 || (bytes & 255) != 0 {
        return;
    }
    let start_bit = off / 256;
    let count = bytes / 256;
    let mut k = 0u32;
    while k < count {
        let bit = start_bit.saturating_add(k);
        let w = (bit / 32) as usize;
        let b = bit & 31;
        if let Some(word) = bits.get_mut(w) {
            *word |= 1u32 << b;
        }
        k += 1;
    }
    *used_bytes = used_bytes.saturating_add(bytes);
    let end = off.saturating_add(bytes);
    *hint = if end >= arena_bytes { 0 } else { end / 256 };
}

/// Clears `[off, off + bytes)` in the GraphArena bitmap (`GclGraphFreeSpace`).
pub fn graph_bitmap_free(
    bits: &mut [u32],
    used_bytes: &mut u32,
    hint: &mut u32,
    off: u32,
    bytes: u32,
) {
    if bytes == 0 || (off & 255) != 0 || (bytes & 255) != 0 {
        return;
    }
    let start_bit = off / 256;
    let count = bytes / 256;
    let mut k = 0u32;
    while k < count {
        let bit = start_bit.saturating_add(k);
        let w = (bit / 32) as usize;
        let b = bit & 31;
        if let Some(word) = bits.get_mut(w) {
            *word &= !(1u32 << b);
        }
        k += 1;
    }
    *used_bytes = used_bytes.saturating_sub(bytes);
    *hint = if *used_bytes != 0 { off / 256 } else { 0 };
}

// --- C ABI wrappers ---

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_graph_layout_nodes(
    param_bytes: *const u32,
    count: u32,
    out_cb_off: *mut u32,
    out_cb_size: *mut u32,
    out_qmd_off: *mut u32,
    out_total_bytes: *mut u32,
) -> u32 {
    if param_bytes.is_null()
        || !param_bytes.is_aligned()
        || count == 0
        || out_cb_off.is_null()
        || !out_cb_off.is_aligned()
        || out_cb_size.is_null()
        || !out_cb_size.is_aligned()
        || out_qmd_off.is_null()
        || !out_qmd_off.is_aligned()
        || out_total_bytes.is_null()
        || !out_total_bytes.is_aligned()
    {
        return 0;
    }
    let n = count as usize;
    let p_s = unsafe { core::slice::from_raw_parts(param_bytes, n) };
    let cb_off_s = unsafe { core::slice::from_raw_parts_mut(out_cb_off, n) };
    let cb_sz_s = unsafe { core::slice::from_raw_parts_mut(out_cb_size, n) };
    let qmd_off_s = unsafe { core::slice::from_raw_parts_mut(out_qmd_off, n) };
    match layout_graph_nodes(p_s, cb_off_s, cb_sz_s, qmd_off_s) {
        Some(total) => {
            unsafe {
                out_total_bytes.write(total);
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_graph_build_node_spec(
    input: *const GclGraphNodeInput,
    node_qmd_off: *const u32,
    count: u32,
    out_spec: *mut QmdNodeSpec,
) -> u32 {
    if input.is_null()
        || !input.is_aligned()
        || node_qmd_off.is_null()
        || !node_qmd_off.is_aligned()
        || out_spec.is_null()
        || !out_spec.is_aligned()
        || count == 0
    {
        return 0;
    }
    let inp = unsafe { &*input };
    let qmd_offs = unsafe { core::slice::from_raw_parts(node_qmd_off, count as usize) };
    match build_graph_node_spec(inp, qmd_offs) {
        Some(spec) => {
            unsafe {
                out_spec.write(spec);
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_graph_pack_chunk(
    ctx: *const GclGraphPackCtx,
    items: *const GclLaunchEx,
    metas: *const GclBatchMeta,
    node_cb_off: *const u32,
    node_cb_size: *const u32,
    node_qmd_off: *const u32,
    start_idx: u32,
    io_wave_idx: *mut u32,
    stage_buf: *mut u32,
    stage_cap_bytes: u32,
    out_next_idx: *mut u32,
    out_chunk_bytes: *mut u32,
) -> u32 {
    if ctx.is_null()
        || !ctx.is_aligned()
        || items.is_null()
        || !items.is_aligned()
        || metas.is_null()
        || !metas.is_aligned()
        || node_cb_off.is_null()
        || !node_cb_off.is_aligned()
        || node_cb_size.is_null()
        || !node_cb_size.is_aligned()
        || node_qmd_off.is_null()
        || !node_qmd_off.is_aligned()
        || io_wave_idx.is_null()
        || !io_wave_idx.is_aligned()
        || stage_buf.is_null()
        || !stage_buf.is_aligned()
        || out_next_idx.is_null()
        || !out_next_idx.is_aligned()
        || out_chunk_bytes.is_null()
        || !out_chunk_bytes.is_aligned()
        || stage_cap_bytes < 4
    {
        return 0;
    }
    let c = unsafe { &*ctx };
    let n = c.total_count as usize;
    if n == 0 {
        return 0;
    }
    let items_s = unsafe { core::slice::from_raw_parts(items, n) };
    let metas_s = unsafe { core::slice::from_raw_parts(metas, n) };
    let cb_off_s = unsafe { core::slice::from_raw_parts(node_cb_off, n) };
    let cb_sz_s = unsafe { core::slice::from_raw_parts(node_cb_size, n) };
    let qmd_off_s = unsafe { core::slice::from_raw_parts(node_qmd_off, n) };
    let stage_words = unsafe { core::slice::from_raw_parts_mut(stage_buf, (stage_cap_bytes / 4) as usize) };
    let wave_in = unsafe { *io_wave_idx };
    match pack_graph_chunk(
        c,
        items_s,
        metas_s,
        cb_off_s,
        cb_sz_s,
        qmd_off_s,
        start_idx as usize,
        wave_in,
        stage_words,
    ) {
        Some((next_idx, chunk_bytes, new_wave)) => {
            unsafe {
                io_wave_idx.write(new_wave);
                out_next_idx.write(next_idx);
                out_chunk_bytes.write(chunk_bytes);
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_pb_emit_sem_execute(
    out: *mut u32,
    cap: u32,
    va: u64,
    payload: u32,
    flags: u32,
) -> u32 {
    if out.is_null() || !out.is_aligned() || cap < 6 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(out, cap as usize) };
    emit_sem_execute(slice, va, payload, flags)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_pb_patch_dag_lmem_ex(
    pb: *mut u32,
    push_words: u32,
    patch_off: u32,
    lmem_va: u64,
    lmem_per_tpc: u64,
    lmem_max_sm_count: u32,
) -> u32 {
    if pb.is_null() || !pb.is_aligned() || push_words == 0 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(pb, push_words as usize) };
    u32::from(patch_dag_lmem_ex(
        slice,
        push_words,
        patch_off,
        lmem_va,
        lmem_per_tpc,
        lmem_max_sm_count,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_pb_patch_dag_lmem(
    pb: *mut u32,
    push_words: u32,
    patch_off: u32,
    lmem_va: u64,
    lmem_per_tpc: u64,
) -> u32 {
    unsafe { gcl_rs_pb_patch_dag_lmem_ex(pb, push_words, patch_off, lmem_va, lmem_per_tpc, 0) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_graph_find_space(
    bits: *const u32,
    bit_words: u32,
    arena_bytes: u32,
    used_bytes: u32,
    hint: u32,
    bytes: u32,
    out_off: *mut u32,
) -> u32 {
    if bits.is_null() || !bits.is_aligned() || out_off.is_null() || !out_off.is_aligned() || bit_words == 0 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts(bits, bit_words as usize) };
    match graph_bitmap_find(slice, arena_bytes, used_bytes, hint, bytes) {
        Some(off) => {
            unsafe { out_off.write(off); }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_graph_commit_space(
    bits: *mut u32,
    bit_words: u32,
    arena_bytes: u32,
    used_bytes: *mut u32,
    hint: *mut u32,
    off: u32,
    bytes: u32,
) {
    if bits.is_null() || !bits.is_aligned() || bit_words == 0
        || used_bytes.is_null() || !used_bytes.is_aligned()
        || hint.is_null() || !hint.is_aligned()
    {
        return;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(bits, bit_words as usize) };
    unsafe {
        let mut u = used_bytes.read();
        let mut h = hint.read();
        graph_bitmap_commit(slice, arena_bytes, &mut u, &mut h, off, bytes);
        used_bytes.write(u);
        hint.write(h);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_graph_free_space(
    bits: *mut u32,
    bit_words: u32,
    used_bytes: *mut u32,
    hint: *mut u32,
    off: u32,
    bytes: u32,
) {
    if bits.is_null() || !bits.is_aligned() || bit_words == 0
        || used_bytes.is_null() || !used_bytes.is_aligned()
        || hint.is_null() || !hint.is_aligned()
    {
        return;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(bits, bit_words as usize) };
    unsafe {
        let mut u = used_bytes.read();
        let mut h = hint.read();
        graph_bitmap_free(slice, &mut u, &mut h, off, bytes);
        used_bytes.write(u);
        hint.write(h);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_cb0_fill_header(
    cb: *mut u32,
    cb_words: u32,
    block: *const u32,
    grid: *const u32,
    va_cb: u64,
) -> u32 {
    if cb.is_null() || !cb.is_aligned() || block.is_null() || !block.is_aligned()
        || grid.is_null() || !grid.is_aligned() || cb_words < 88
    {
        return 0;
    }
    let bs = unsafe { core::slice::from_raw_parts(block, 3) };
    let gs = unsafe { core::slice::from_raw_parts(grid, 3) };
    let b = [get_u32(bs, 0), get_u32(bs, 1), get_u32(bs, 2)];
    let g = [get_u32(gs, 0), get_u32(gs, 1), get_u32(gs, 2)];
    let slice = unsafe { core::slice::from_raw_parts_mut(cb, cb_words as usize) };
    u32::from(fill_cb0_header(slice, b, g, va_cb))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_qmd_build_node(
    qmd: *mut u32,
    qmd_words: u32,
    spec: *const QmdNodeSpec,
) -> u32 {
    if qmd.is_null() || !qmd.is_aligned() || spec.is_null() || !spec.is_aligned() || qmd_words < 64 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(qmd, qmd_words as usize) };
    let s = unsafe { &*spec };
    u32::from(build_qmd_node(slice, s))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_qmd_patch_fast0(
    qmd: *mut u32,
    qmd_words: u32,
    spec: *const QmdFastPatchSpec,
) -> u32 {
    if qmd.is_null() || !qmd.is_aligned() || spec.is_null() || !spec.is_aligned() || qmd_words < 51 {
        return 0;
    }
    let qmd_s = unsafe { core::slice::from_raw_parts_mut(qmd, qmd_words as usize) };
    let sp = unsafe { &*spec };
    u32::from(patch_qmd_fast0(qmd_s, sp))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_qmd_patch_fast(
    cb: *mut u32,
    cb_words: u32,
    qmd: *mut u32,
    qmd_words: u32,
    block: *const u32,
    grid: *const u32,
    va_cb: u64,
    boot0: u32,
    regs_packed: u32,
    cb3_bytes: u32,
    cb4_bytes: u32,
    tag: u32,
) -> u32 {
    if cb.is_null() || !cb.is_aligned() || qmd.is_null() || !qmd.is_aligned()
        || block.is_null() || !block.is_aligned() || grid.is_null() || !grid.is_aligned()
        || cb_words < 18 || qmd_words < 27
    {
        return 0;
    }
    let bs = unsafe { core::slice::from_raw_parts(block, 3) };
    let gs = unsafe { core::slice::from_raw_parts(grid, 3) };
    let b = [get_u32(bs, 0), get_u32(bs, 1), get_u32(bs, 2)];
    let g = [get_u32(gs, 0), get_u32(gs, 1), get_u32(gs, 2)];
    let cb_s = unsafe { core::slice::from_raw_parts_mut(cb, cb_words as usize) };
    let qmd_s = unsafe { core::slice::from_raw_parts_mut(qmd, qmd_words as usize) };
    u32::from(patch_fast_launch(
        cb_s, qmd_s, b, g, va_cb, boot0, regs_packed, cb3_bytes, cb4_bytes, tag,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_dag_scan_header(
    rep3: *const u64,
    count: u32,
    emit_state: u32,
    has_lmem: u32,
    has_tex: u32,
    tex_gen: u32,
    max_chunk_bytes: u32,
    out_used_sem_mask: *mut u32,
    out_push_words: *mut u32,
    out_push_bytes: *mut u32,
) -> u32 {
    if rep3.is_null() || !rep3.is_aligned() || count < 2
        || out_used_sem_mask.is_null() || !out_used_sem_mask.is_aligned()
        || out_push_words.is_null() || !out_push_words.is_aligned()
        || out_push_bytes.is_null() || !out_push_bytes.is_aligned()
    {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts(rep3, count as usize) };
    match scan_dag_header(
        slice,
        emit_state != 0,
        has_lmem != 0,
        has_tex != 0,
        tex_gen,
        max_chunk_bytes,
    ) {
        Some((mask, words, bytes)) => {
            unsafe {
                out_used_sem_mask.write(mask);
                out_push_words.write(words);
                out_push_bytes.write(bytes);
            }
            1
        }
        None => 0,
    }
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_dag_emit_pushbuf_ex(
    out: *mut u32,
    out_cap_words: u32,
    rep3: *const u64,
    node_qmd_off: *const u32,
    count: u32,
    base_va: u64,
    dag_sem_base: u64,
    used_sem_mask: u32,
    emit_state: u32,
    compute_class: u32,
    lmem_va: u64,
    lmem_per_tpc: u64,
    lmem_max_sm_count: u32,
    has_tex: u32,
    tex_gen: u32,
    tsc_va: u64,
    tic_va: u64,
    out_lmem_patch_off: *mut u32,
) -> u32 {
    if out.is_null() || !out.is_aligned() || rep3.is_null() || !rep3.is_aligned()
        || node_qmd_off.is_null() || !node_qmd_off.is_aligned() || out_cap_words == 0
    {
        return 0;
    }
    let out_s = unsafe { core::slice::from_raw_parts_mut(out, out_cap_words as usize) };
    let r_s = unsafe { core::slice::from_raw_parts(rep3, count as usize) };
    let q_s = unsafe { core::slice::from_raw_parts(node_qmd_off, count as usize) };
    match emit_dag_pushbuf_ex(
        out_s,
        r_s,
        q_s,
        base_va,
        dag_sem_base,
        used_sem_mask,
        emit_state != 0,
        compute_class,
        lmem_va,
        lmem_per_tpc,
        lmem_max_sm_count,
        has_tex != 0,
        tex_gen,
        tsc_va,
        tic_va,
    ) {
        Some((nw, patch_off)) => {
            if !out_lmem_patch_off.is_null() && out_lmem_patch_off.is_aligned() {
                unsafe {
                    out_lmem_patch_off.write(patch_off);
                }
            }
            nw
        }
        None => 0,
    }
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_dag_emit_pushbuf(
    out: *mut u32,
    out_cap_words: u32,
    rep3: *const u64,
    node_qmd_off: *const u32,
    count: u32,
    base_va: u64,
    dag_sem_base: u64,
    used_sem_mask: u32,
    emit_state: u32,
    compute_class: u32,
    lmem_va: u64,
    lmem_per_tpc: u64,
    has_tex: u32,
    tex_gen: u32,
    tsc_va: u64,
    tic_va: u64,
    out_lmem_patch_off: *mut u32,
) -> u32 {
    unsafe {
        gcl_rs_dag_emit_pushbuf_ex(
            out,
            out_cap_words,
            rep3,
            node_qmd_off,
            count,
            base_va,
            dag_sem_base,
            used_sem_mask,
            emit_state,
            compute_class,
            lmem_va,
            lmem_per_tpc,
            0,
            has_tex,
            tex_gen,
            tsc_va,
            tic_va,
            out_lmem_patch_off,
        )
    }
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_hw_decode_telemetry(
    raw_tsens: u32,
    raw_t0: u32,
    pwm_div: u32,
    pwm_act: u32,
    raw_gpc_pll: u32,
    raw_mpll: u32,
    raw_pgraph: u32,
    pending: u32,
    boost_word: u32,
    vm_word44: u32,
    out6: *mut u64,
) {
    if out6.is_null() || !out6.is_aligned() {
        return;
    }
    let mut tmp = [0u64; 6];
    decode_telemetry(
        raw_tsens,
        raw_t0,
        pwm_div,
        pwm_act,
        raw_gpc_pll,
        raw_mpll,
        raw_pgraph,
        pending != 0,
        boost_word,
        vm_word44,
        &mut tmp,
    );
    let dst = unsafe { core::slice::from_raw_parts_mut(out6, 6) };
    let mut i = 0usize;
    while i < 6 {
        if let (Some(slot), Some(&val)) = (dst.get_mut(i), tmp.get(i)) {
            *slot = val;
        }
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOOT0_GA102: u32 = 0x1720_00A1;

    #[test]
    fn cb0_header_defaults_and_va() {
        let mut cb = [0xDEAD_BEEFu32; 96];
        assert!(fill_cb0_header(&mut cb[..88], [0, 64, 0], [8, 0, 2], 0x80_4041_0000));
        assert_eq!(&cb[0..6], &[1, 64, 1, 8, 1, 2]);
        assert_eq!(cb[6], 0xFE00_0000);
        assert_eq!(cb[8], 0xFF00_0000);
        assert_eq!(cb[10], 0x00FF_FDC0);
        assert_eq!(cb[16], 0x4041_0000);
        assert_eq!(cb[17], 0x80);
        assert_eq!(cb[87], 0);
        assert_eq!(cb[88], 0xDEAD_BEEF);

        assert!(fill_cb0_header(&mut cb, [1, 1, 1], [1, 1, 1], 0x80_4041_0000));
        assert_eq!(cb[88], 0);
        assert_eq!(cb[95], 0);
    }

    #[test]
    fn qmd_build_node_matches_graph_and_batch_semantics() {
        let spec = QmdNodeSpec {
            block: [256, 1, 1],
            grid: [128, 2, 1],
            shared_bytes: 16_384,
            regs_packed: 48 | (3 << 8),
            lmem_bytes: 128,
            boot0: BOOT0_GA102,
            cb0_va: 0xBF82_8000_00,
            cb0_size: 0x200,
            qmd5: 0x28 << 26,
            code_va: 0xBF80_6000_00,
            code_bytes: 1024,
            is_last_batch: 1,
            dep_cnt: 2,
            dep_action: 4,
            next_qmd_va: 0xBF82_8003_00,
            sem_va: 0x80_4040_C000,
            sem_val: 77,
            sem_release_wfi: 1,
            cb2_va: 0xBF80_4000_00,
            cb2_bytes: 33,
            cb2_inv: 1,
            cb3_va: 0xBF80_4100_00,
            cb3_bytes: 64,
            cb3_inv: 0,
            cb4_va: 0xBF80_4200_00,
            cb4_bytes: 16,
            cb4_inv: 1,
            pad: 0,
        };
        let mut qmd = [0xFFFF_FFFFu32; 64];
        assert!(build_qmd_node(&mut qmd, &spec));
        assert_eq!(qmd[4], (1 << 6) | (2 << 14));
        assert_eq!(qmd[5], 0x28 << 26);
        assert_eq!(qmd[11], (1 << 16) | (1 << 26));
        assert_eq!(&qmd[12..15], &[128, 2, 1]);
        assert_eq!(qmd[15], (spec.next_qmd_va >> 8) as u32);
        assert_eq!(qmd[16], 1 | (4 << 1));
        assert_eq!(qmd[20] & ((1 << 2) | (1 << 3) | (1 << 4)), 0x1C);
        assert_eq!(qmd[23], 3 << 27);
        assert_eq!(qmd[24], 0x4040_C000);
        assert_eq!(qmd[25], 0x80 | (1 << 19) | (1 << 23) | (1 << 30));
        assert_eq!(qmd[26], 77);
        assert_eq!(qmd[33], 0xBF | (1 << 18) | ((0x200 / 16) << 19));
        assert_eq!(qmd[37], 0xBF | (1 << 18) | (3 << 19));
        assert_eq!(qmd[39], 0xBF | (4 << 19));
        assert_eq!(qmd[41], 0xBF | (1 << 18) | (1 << 19));
        assert_eq!(qmd[50], lmem_high_size(128));
        assert_eq!(qmd[51] >> 24, 0x86);
        assert_eq!((qmd[51] >> 9) & 0x1FF, 4);
    }

    #[test]
    fn fast_launch_patches_deltas_only() {
        let mut cb = [0u32; 20];
        let mut qmd = [0u32; 64];
        assert!(patch_fast_launch(
            &mut cb,
            &mut qmd,
            [128, 1, 1],
            [4, 2, 1],
            0x80_4041_0000,
            BOOT0_GA102,
            32 | (2 << 8),
            64,
            0,
            99
        ));
        assert_eq!(&cb[0..6], &[128, 1, 1, 4, 2, 1]);
        assert_eq!(qmd[18], (3 << 4) | (128 << 16));
        assert_eq!(qmd[19], 1 | (1 << 16));
        assert_eq!(&qmd[12..15], &[4, 2, 1]);
        assert_eq!(qmd[20], 1 | (32 << 8) | (1 << 17) | (1 << 3));
        assert_eq!(qmd[23], 2 << 27);
        assert_eq!(qmd[26], 99);
    }

    #[test]
    fn dag_scan_and_emit_roundtrip() {
        let rep3 = [
            DAG_FLAG_HEAD | DAG_FLAG_TAIL_SEM | DAG_FLAG_DEP_DECR | 2u64 | (0u64 << DAG_SEM_SHIFT),
            DAG_FLAG_HEAD | DAG_FLAG_TAIL_SEM | (1u64 << DAG_SEM_SHIFT) | DAG_FLAG_WAVE_JOIN | (2u64 << DAG_NBRANCH_SHIFT),
            DAG_FLAG_HEAD | (2u64 << DAG_DEP_CNT_SHIFT),
        ];
        let qmd_offs = [0x200u32, 0x500u32, 0x800u32];
        let (mask, words, bytes) =
            scan_dag_header(&rep3, true, true, true, 1, 2 * 1024 * 1024).unwrap();
        assert_eq!(mask, 0b11);
        assert_eq!(words, (8 + 7 + 12) + 4 + 6 * 2 + 4 * 3 + 6 * 2);
        assert_eq!(bytes, ((words * 4) + 255) & !255);

        let mut pb = [0u32; 128];
        let (nw, lmem_off) = emit_dag_pushbuf(
            &mut pb,
            &rep3,
            &qmd_offs,
            0xBF82_8000_00,
            0xBF82_8010_00,
            mask,
            true,
            0xC7C0,
            0x80_9000_0000,
            0x20000,
            true,
            1,
            0xBF80_4480_00,
            0xBF80_4400_00,
        )
        .unwrap();
        assert_eq!(nw, words);
        assert_eq!(lmem_off, 8);
        assert_eq!(pb[1], 0xC7C0);
        assert_eq!(pb[14], 0xFF);
        // Verify throttled MAX_SM_COUNT=1 emit + patch_dag_lmem_ex
        let (nw_th, lmem_off_th) = emit_dag_pushbuf_ex(
            &mut pb,
            &rep3,
            &qmd_offs,
            0xBF82_8000_00,
            0xBF82_8010_00,
            mask,
            true,
            0xC7C0,
            0x0400_0000_0000,
            0x0C_0000_0000,
            1,
            true,
            1,
            0xBF80_4480_00,
            0xBF80_4400_00,
        )
        .unwrap();
        assert_eq!(nw_th, words);
        assert_eq!(lmem_off_th, 8);
        assert_eq!(pb[14], 1);
        assert!(patch_dag_lmem_ex(&mut pb, nw_th, lmem_off_th, 0x80_9000_0000, 0x20000, 0));
        assert_eq!(pb[14], 0xFF);
        // Verify tail overflow check
        let mut tiny = [0u32; 4];
        assert!(emit_dag_pushbuf(
            &mut tiny, &rep3, &qmd_offs, 0, 0, mask, true, 0xC7C0, 0, 0, false, 0, 0, 0
        ).is_none());
    }

    #[test]
    fn telemetry_decode_all_paths() {
        let mut out = [0u64; 6];
        // Valid TEMPENC (65C), fan 50%, GPC 1890 MHz (ndiv=70, m=1, p=1), MEM 1080 MHz, busy
        let gpc_pll = 1 | (70 << 8) | (1 << 16);
        let mpll = 1 | (40 << 8) | (1 << 16);
        decode_telemetry(0x2000_0000 | (65 << 8), 0, 1000, 500, gpc_pll, mpll, 1, false, 0xAA, 0xBB, &mut out);
        assert_eq!(out[0] & 0xFFFF, 65);
        assert_eq!((out[0] >> 16) & 0xFFFF, 50);
        assert_eq!(out[0] >> 32, 0xAA);
        assert_eq!(out[1] & 0xFFFF_FFFF, 1890);
        assert_eq!(out[1] >> 32, 1080);
        assert_eq!(out[2] & 0xFFFF_FFFF, 100);
        assert_eq!(out[2] >> 32, 75);
        assert_eq!(out[3], 30_000 + 250_000 + 25 * 1500);
        assert_eq!(out[5] >> 32, 0xBB);

        // Fallback t0 + pending only
        decode_telemetry(0, 42, 0, 0, 1 | (32 << 8) | (1 << 16), 0, 0, true, 0, 0, &mut out);
        assert_eq!(out[0] & 0xFFFF, 42);
        assert_eq!(out[1] & 0xFFFF_FFFF, 0); // 864 MHz filtered
        assert_eq!(out[2] & 0xFFFF_FFFF, 50);
    }

    #[test]
    fn graph_bitmap_alloc_wrap_and_free() {
        let mut bits = [0u32; 4]; // 128 bits * 256 B = 32 KiB
        let arena = 128u32 * 256;
        let mut used = 0u32;
        let mut hint = 0u32;

        let off0 = graph_bitmap_find(&bits, arena, used, hint, 1024).unwrap();
        assert_eq!(off0, 0);
        graph_bitmap_commit(&mut bits, arena, &mut used, &mut hint, off0, 1024);
        assert_eq!((used, hint), (1024, 4));

        // Force wrap by hinting near the end where 2048B won't fit.
        let off_wrap = graph_bitmap_find(&bits, arena, used, 126, 2048).unwrap();
        assert_eq!(off_wrap, 1024);
        graph_bitmap_commit(&mut bits, arena, &mut used, &mut hint, off_wrap, 2048);
        assert_eq!((used, hint), (3072, 12));

        // Reject unaligned & oversized requests.
        assert_eq!(graph_bitmap_find(&bits, arena, used, hint, 100), None);
        assert_eq!(graph_bitmap_find(&bits, arena, used, hint, arena), None);

        // Free first block -> hint moves back to 0.
        graph_bitmap_free(&mut bits, &mut used, &mut hint, off0, 1024);
        assert_eq!((used, hint), (2048, 0));
        assert_eq!(graph_bitmap_find(&bits, arena, used, hint, 1024), Some(0));

        // Free remaining -> hint & used return to 0.
        graph_bitmap_free(&mut bits, &mut used, &mut hint, off_wrap, 2048);
        assert_eq!((used, hint), (0, 0));
        assert!(bits.iter().all(|&w| w == 0));
    }

    #[test]
    fn sem_execute_and_dag_lmem_patch() {
        let mut buf = [0u32; 6];
        assert_eq!(emit_sem_execute(&mut buf[..5], 0x80_4040_C000, 42, 0x0010_0001), 0);
        assert_eq!(emit_sem_execute(&mut buf, 0x80_4040_C000, 42, 0x0010_0001), 6);
        assert_eq!(buf[0], method_hdr(0, 1, 5, 0x5C));
        assert_eq!(buf[1], 0x4040_C000);
        assert_eq!(buf[2], 0x80);
        assert_eq!(buf[3], 42);
        assert_eq!(buf[4], 0);
        assert_eq!(buf[5], 0x0010_0001);

        let mut pb = [0u32; 16];
        assert!(!patch_dag_lmem(&mut pb, 16, 0, 0x1_0000_2000, 0x3_0000_4000));
        assert!(!patch_dag_lmem(&mut pb, 12, 8, 0x1_0000_2000, 0x3_0000_4000));
        assert!(patch_dag_lmem(&mut pb, 16, 8, 0x1_0000_2000, 0x3_0000_4000));
        assert_eq!(pb[9], 0x1);
        assert_eq!(pb[10], 0x0000_2000);
        assert_eq!(pb[12], 0x3);
        assert_eq!(pb[13], 0x0000_4000);
    }

    #[test]
    fn graph_layout_nodes_linear_and_bounds() {
        let params = [0u32, 32, 4096];
        let mut cb_off = [0u32; 3];
        let mut cb_sz = [0u32; 3];
        let mut qmd_off = [0u32; 3];
        let total = layout_graph_nodes(&params, &mut cb_off, &mut cb_sz, &mut qmd_off).unwrap();
        // Node 0: (0x160 + 0 + 255) & !255 = 0x200 = 512; qmd @ 512, end 768
        // Node 1: (0x160 + 32 + 255) & !255 = 0x200 = 512; cb @ 768, qmd @ 1280, end 1536
        // Node 2: (0x160 + 4096 + 255) & !255 = 0x1200 = 4608; cb @ 1536, qmd @ 6144, end 6400
        assert_eq!(cb_sz, [512, 512, 4608]);
        assert_eq!(cb_off, [0, 768, 1536]);
        assert_eq!(qmd_off, [512, 1280, 6144]);
        assert_eq!(total, 6400);

        // Reject param_bytes > 4096
        let bad = [16u32, 4097];
        let mut b_cb_off = [0u32; 2];
        let mut b_cb_sz = [0u32; 2];
        let mut b_qmd_off = [0u32; 2];
        assert!(layout_graph_nodes(&bad, &mut b_cb_off, &mut b_cb_sz, &mut b_qmd_off).is_none());

        // C ABI wrapper: null and >4096 return 0, valid returns 1
        let mut abi_total = 0u32;
        unsafe {
            assert_eq!(
                gcl_rs_graph_layout_nodes(
                    core::ptr::null(),
                    2,
                    b_cb_off.as_mut_ptr(),
                    b_cb_sz.as_mut_ptr(),
                    b_qmd_off.as_mut_ptr(),
                    &mut abi_total
                ),
                0
            );
            assert_eq!(
                gcl_rs_graph_layout_nodes(
                    bad.as_ptr(),
                    2,
                    b_cb_off.as_mut_ptr(),
                    b_cb_sz.as_mut_ptr(),
                    b_qmd_off.as_mut_ptr(),
                    &mut abi_total
                ),
                0
            );
            assert_eq!(
                gcl_rs_graph_layout_nodes(
                    params.as_ptr(),
                    3,
                    cb_off.as_mut_ptr(),
                    cb_sz.as_mut_ptr(),
                    qmd_off.as_mut_ptr(),
                    &mut abi_total
                ),
                1
            );
            assert_eq!(abi_total, 6400);
        }
    }

    #[test]
    fn graph_build_node_spec_dag_dep_decr_and_cb_fallback() {
        let qmd_offs = [0x200u32, 0x500u32, 0x800u32];
        let base_va = 0xBF82_8000_00u64;
        let dag_sem_base = 0xBF82_8010_00u64;

        // DAG node 0: dep_cnt=3, next=2 with DAG_FLAG_DEP_DECR -> dep_action=4,
        // tail_sem slot=5 with wave_idx=4 -> sem_val=(4>>1)+1=3,
        // CB3/CB4 unset -> fallback to fallback_cb3/fallback_cb4.
        let inp_dag = GclGraphNodeInput {
            block: [128, 1, 1],
            grid: [16, 1, 1],
            shared_bytes: 1024,
            regs_packed: 32,
            lmem_bytes: 64,
            boot0: BOOT0_GA102,
            cb0_va: base_va,
            cb0_size: 0x200,
            node_idx: 0,
            code_va: 0xBF80_6000_00,
            code_bytes: 512,
            is_dag: 1,
            first_rep2: 0,
            rep3: DAG_FLAG_DEP_DECR
                | DAG_FLAG_TAIL_SEM
                | (3u64 << DAG_DEP_CNT_SHIFT)
                | (5u64 << DAG_SEM_SHIFT)
                | 2u64,
            base_va,
            dag_sem_base,
            wave_idx: 4,
            cb2_va: 0xBF80_4000_00,
            cb2_bytes: 64,
            cb3_va: 0,
            cb3_bytes: 0,
            fallback_cb3_va: 0xBF80_4100_00,
            fallback_cb3_bytes: 128,
            cb4_va: 0xBF80_4200_00,
            cb4_bytes: 0, // zero bytes -> falls back to fallback_cb4
            fallback_cb4_va: 0xBF80_4300_00,
            fallback_cb4_bytes: 256,
        };

        let spec = build_graph_node_spec(&inp_dag, &qmd_offs).unwrap();
        assert_eq!(spec.qmd5, 0x38 << 26);
        assert_eq!(spec.is_last_batch, 0);
        assert_eq!(spec.dep_cnt, 3);
        assert_eq!(spec.dep_action, 4);
        assert_eq!(spec.next_qmd_va, base_va + 0x800);
        assert_eq!(spec.sem_va, dag_sem_base + 5 * 16);
        assert_eq!(spec.sem_val, 3);
        assert_eq!(spec.cb2_va, 0xBF80_4000_00);
        assert_eq!(spec.cb2_bytes, 64);
        assert_eq!(spec.cb2_inv, 1);
        assert_eq!(spec.cb3_va, 0xBF80_4100_00);
        assert_eq!(spec.cb3_bytes, 128);
        assert_eq!(spec.cb3_inv, 1);
        assert_eq!(spec.cb4_va, 0xBF80_4300_00);
        assert_eq!(spec.cb4_bytes, 256);
        assert_eq!(spec.cb4_inv, 1);

        // DAG node without DAG_FLAG_DEP_DECR -> dep_action=1, explicit CB3/CB4 override fallback
        let mut inp_dag_launch = inp_dag;
        inp_dag_launch.node_idx = 1;
        inp_dag_launch.rep3 = 2u64; // next=2, no DEP_DECR, dep_cnt=0
        inp_dag_launch.cb3_va = 0xBF80_4400_00;
        inp_dag_launch.cb3_bytes = 32;
        inp_dag_launch.cb4_va = 0xBF80_4500_00;
        inp_dag_launch.cb4_bytes = 48;
        let spec_launch = build_graph_node_spec(&inp_dag_launch, &qmd_offs).unwrap();
        assert_eq!(spec_launch.qmd5, 0x08 << 26);
        assert_eq!(spec_launch.dep_cnt, 0);
        assert_eq!(spec_launch.dep_action, 1);
        assert_eq!(spec_launch.next_qmd_va, base_va + 0x800);
        assert_eq!(spec_launch.cb3_va, 0xBF80_4400_00);
        assert_eq!(spec_launch.cb3_bytes, 32);
        assert_eq!(spec_launch.cb4_va, 0xBF80_4500_00);
        assert_eq!(spec_launch.cb4_bytes, 48);

        // Linear non-last node & last node
        let mut inp_lin = inp_dag;
        inp_lin.is_dag = 0;
        inp_lin.first_rep2 = 1; // bit 0 set -> qmd5 = 0x08 << 26 even at s=0
        let spec_lin0 = build_graph_node_spec(&inp_lin, &qmd_offs).unwrap();
        assert_eq!(spec_lin0.qmd5, 0x08 << 26);
        assert_eq!(spec_lin0.dep_cnt, 0);
        assert_eq!(spec_lin0.dep_action, 1);
        assert_eq!(spec_lin0.next_qmd_va, base_va + 0x500);
        assert_eq!(spec_lin0.sem_va, 0);

        inp_lin.node_idx = 2;
        let spec_lin_last = build_graph_node_spec(&inp_lin, &qmd_offs).unwrap();
        assert_eq!(spec_lin_last.is_last_batch, 1);
        assert_eq!(spec_lin_last.dep_action, 0);
        assert_eq!(spec_lin_last.next_qmd_va, 0);
    }

    #[test]
    fn graph_pack_chunk_multi_chunk_and_dag_wave() {
        let mut items = [GclLaunchEx {
            magic: 0,
            grid: [4, 2, 1],
            block: [64, 1, 1],
            shared_bytes: 512,
            regs: 32,
            lmem_bytes: 0,
            prog_id: 1,
            buf_count: 0,
            param_bytes: 13,
            buf_ids: [0; 8],
            buf_offs: [0; 8],
            params: [0u8; 4096],
            rep: [0; 4],
        }; 3];
        // Write 13 non-word-aligned param bytes into node 0 and 8 bytes into node 1
        for k in 0..13usize {
            items[0].params[k] = (0xA0 + k) as u8;
        }
        items[1].param_bytes = 8;
        items[1].params[0..8].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        items[2].param_bytes = 0;

        // DAG wave join on node 0 -> increments wave_idx from 0 to 1 for node 1
        items[0].rep[3] = DAG_FLAG_WAVE_JOIN | DAG_FLAG_TAIL_SEM | (2u64 << DAG_SEM_SHIFT) | 1u64;
        items[1].rep[3] = DAG_FLAG_TAIL_SEM | (3u64 << DAG_SEM_SHIFT) | 2u64;
        items[2].rep[3] = 0xFFFF;

        let metas = [
            GclBatchMeta {
                code_va: 0xBF80_6000_00,
                cb2_va: 0xBF80_4000_00,
                cb2_bytes: 64,
                cb3_bytes: 0,
                cb3_va: 0,
                cb4_va: 0,
                cb4_bytes: 0,
                code_bytes: 512,
            },
            GclBatchMeta {
                code_va: 0xBF80_6010_00,
                cb2_va: 0,
                cb2_bytes: 0,
                cb3_bytes: 32,
                cb3_va: 0xBF80_4400_00,
                cb4_va: 0,
                cb4_bytes: 0,
                code_bytes: 256,
            },
            GclBatchMeta {
                code_va: 0xBF80_6020_00,
                cb2_va: 0,
                cb2_bytes: 0,
                cb3_bytes: 0,
                cb3_va: 0,
                cb4_va: 0,
                cb4_bytes: 0,
                code_bytes: 256,
            },
        ];

        let pbytes = [items[0].param_bytes, items[1].param_bytes, items[2].param_bytes];
        let mut cb_off = [0u32; 3];
        let mut cb_sz = [0u32; 3];
        let mut qmd_off = [0u32; 3];
        let total = layout_graph_nodes(&pbytes, &mut cb_off, &mut cb_sz, &mut qmd_off).unwrap();
        // Each node is 512B CB0 + 256B QMD = 768B; total = 2304B
        assert_eq!(total, 2304);

        let ctx = GclGraphPackCtx {
            first_rep2: 0,
            base_va: 0xBF82_8000_00,
            dag_sem_base: 0xBF82_8010_00,
            fallback_cb3_va: 0xBF80_4100_00,
            fallback_cb4_va: 0xBF80_4200_00,
            boot0: BOOT0_GA102,
            is_dag: 1,
            fallback_cb3_bytes: 128,
            fallback_cb4_bytes: 64,
            total_count: 3,
            _pad: 0,
        };

        // Stage cap of 1536 bytes fits exactly 2 nodes (2 * 768 = 1536), forcing a 2-chunk split!
        let mut stage = [0u32; 1536 / 4];
        let (next1, bytes1, wave1) = pack_graph_chunk(
            &ctx, &items, &metas, &cb_off, &cb_sz, &qmd_off, 0, 0, &mut stage,
        )
        .unwrap();
        assert_eq!(next1, 2);
        assert_eq!(bytes1, 1536);
        assert_eq!(wave1, 1);

        // Verify node 0 CB0 header, 13-byte params at 0x160 (word 88), and QMD at word 128
        assert_eq!(stage[0], 64);
        assert_eq!(stage[3], 4);
        assert_eq!(stage[88], u32::from_le_bytes([0xA0, 0xA1, 0xA2, 0xA3]));
        assert_eq!(stage[91], u32::from_le_bytes([0xAC, 0, 0, 0]));
        assert_eq!(stage[128 + 48], 0xBF80_6000_00u64 as u32);

        // Verify node 1 QMD (at offset 768 + 512 = 1280 -> word 320) got wave_idx=1 -> sem_val=(1>>1)+1=1
        assert_eq!(stage[320 + 26], 1);

        // Pack remaining node 2 via FFI entry point
        let mut wave_ffi = wave1;
        let mut next2 = 0u32;
        let mut bytes2 = 0u32;
        unsafe {
            assert_eq!(
                gcl_rs_graph_pack_chunk(
                    &ctx,
                    items.as_ptr(),
                    metas.as_ptr(),
                    cb_off.as_ptr(),
                    cb_sz.as_ptr(),
                    qmd_off.as_ptr(),
                    next1,
                    &mut wave_ffi,
                    stage.as_mut_ptr(),
                    1536,
                    &mut next2,
                    &mut bytes2,
                ),
                1
            );
        }
        assert_eq!(next2, 3);
        assert_eq!(bytes2, 768);
        assert_eq!(wave_ffi, 1);
        // Node 2 is last batch -> qmd[11] bit 16 set
        assert_ne!(stage[128 + 11] & (1u32 << 16), 0);

        // Reject missing code_va == 0
        let mut bad_metas = metas;
        bad_metas[1].code_va = 0;
        assert!(pack_graph_chunk(
            &ctx, &items, &bad_metas, &cb_off, &cb_sz, &qmd_off, 0, 0, &mut stage
        )
        .is_none());

        // Reject stage too small for a single node
        let mut tiny = [0u32; 64];
        assert!(pack_graph_chunk(
            &ctx, &items, &metas, &cb_off, &cb_sz, &qmd_off, 0, 0, &mut tiny
        )
        .is_none());
    }

    #[test]
    fn patch_qmd_fast0_matches_full_build_word_diffs() {
        let base_spec = QmdNodeSpec {
            block: [128, 1, 1],
            grid: [16, 1, 1],
            shared_bytes: 0,
            regs_packed: 32 | (1 << 16),
            lmem_bytes: 0,
            boot0: BOOT0_GA102,
            cb0_va: 0x80_4041_0000,
            cb0_size: 0x160 + 4096,
            qmd5: 0,
            code_va: 0xBF80_0000_00,
            code_bytes: 4096,
            is_last_batch: 1,
            dep_cnt: 0,
            dep_action: 0,
            next_qmd_va: 0,
            sem_va: 0x80_4040_C000,
            sem_val: 1,
            sem_release_wfi: 1,
            cb2_va: 0,
            cb2_bytes: 0,
            cb2_inv: 0,
            cb3_va: 0xBF80_4100_00,
            cb3_bytes: 0,
            cb3_inv: 1,
            cb4_va: 0xBF80_4200_00,
            cb4_bytes: 0,
            cb4_inv: 1,
            pad: 0,
        };

        let mut qmd_patched = [0u32; 64];
        assert!(build_qmd_node(&mut qmd_patched, &base_spec));
        let before = qmd_patched;

        // Now build a fresh QMD with updated launch parameters (grid, block, shared, regs, qmd5, tag, CB3/CB4)
        let mut full_spec = base_spec;
        full_spec.block = [64, 2, 4];
        full_spec.grid = [32, 3, 2];
        full_spec.shared_bytes = 12_300;
        full_spec.regs_packed = 64 | (4 << 16) | (2 << 24);
        full_spec.qmd5 = 0x3F << 26;
        full_spec.sem_val = 42;
        full_spec.cb3_va = 0xBF80_4100_00;
        full_spec.cb3_bytes = 256;
        full_spec.cb4_va = 0xBF80_4200_00;
        full_spec.cb4_bytes = 512;

        let mut qmd_full = [0u32; 64];
        assert!(build_qmd_node(&mut qmd_full, &full_spec));

        // Patch qmd_patched in-place using gcl_rs_qmd_patch_fast0
        let fp = QmdFastPatchSpec {
            block: full_spec.block,
            grid: full_spec.grid,
            shared_bytes: full_spec.shared_bytes,
            regs_packed: full_spec.regs_packed,
            lmem_bytes: full_spec.lmem_bytes,
            boot0: full_spec.boot0,
            qmd5: full_spec.qmd5,
            tag: full_spec.sem_val,
            cb3_va: full_spec.cb3_va,
            cb3_bytes: full_spec.cb3_bytes,
            cb4_bytes: full_spec.cb4_bytes,
            cb4_va: full_spec.cb4_va,
        };
        unsafe {
            assert_eq!(gcl_rs_qmd_patch_fast0(qmd_patched.as_mut_ptr(), 64, &fp), 1);
            assert_eq!(gcl_rs_qmd_patch_fast0(core::ptr::null_mut(), 64, &fp), 0);
            assert_eq!(gcl_rs_qmd_patch_fast0(qmd_patched.as_mut_ptr(), 50, &fp), 0);
        }

        // Exact 64-word match with a full rebuild!
        assert_eq!(qmd_patched, qmd_full);

        // Verify untouched words (e.g., code_va at 48..49, cb0 at 32..33, sem_va at 24..25, sass ver at 51)
        for &idx in &[4usize, 11, 24, 25, 32, 33, 48, 49, 51] {
            assert_eq!(qmd_patched[idx], before[idx], "word {idx} should stay intact");
        }
    }
}
