// SPDX-License-Identifier: GPL-2.0-only
//! Panic-free `#![no_std]` universal QMD v2.02 / v3.00 / v4.00+ packet builder,
//! batch launch packer, GPFIFO graph-exec planner, code-arena allocator/stager,
//! CE ring-slot planner, and control/arena page-table builder shared by
//! `gcl_kmdf.sys` and `gcl_wddm.sys`.
//!
//! Supported NVIDIA architectures (zero GPU-model hardcodes):
//! - Turing (`chip 0x160..=0x16F`, SM 7.5): QMD v2.02 (`NVC5C0_QMDV02_02`)
//! - Ampere GA100/GA10x (`chip 0x170..=0x17F`, SM 8.0/8.6): QMD v3.00 (`NVC6C0_QMDV03_00`)
//! - Ada Lovelace (`chip 0x190..=0x19F`, SM 8.9): QMD v3.00 (`NVC6C0_QMDV03_00`)
//! - Hopper (`chip 0x180..=0x18F`, SM 9.0): QMD v4.00 (`NVC9C0_QMDV04_00`)
//! - Blackwell DC (`chip 0x1A0..=0x1AF`, SM 10.0): QMD v4.00 (`NVCBC0_QMDV04_00`)
//! - Blackwell GB20x (`chip 0x1B0..=0x1BF`, SM 12.0): QMD v4.01 (`NVCBC0_QMDV04_00+`)
//!
//! Compiled into `gcl_policy.obj` with `PANIC_SYMS=0` (strictly `.get()`/`.get_mut()`,
//! checked/saturating/wrapping arithmetic, no runtime panics).

use crate::ce_pushbuf::{gcl_hw_emit_channel_state_ex, gcl_hw_emit_compute_push_ex};
use crate::hw_packets::{gcl_rs_pkt_gpfifo_entry, gcl_rs_pkt_qmd_select_qmd5};
use crate::mmu_pte::{gcl_mmu_pde_sys, gcl_mmu_pte_sys, gcl_mmu_pte_vid};
use crate::qmd_graph::{
    GCL_CB0_HDR_BYTES, GCL_MAX_PARAM_BYTES, GclBatchMeta, GclLaunchEx, QmdFastPatchSpec,
    QmdNodeSpec, emit_sem_execute, fill_cb0_header,
};
use crate::qmd_v3::{
    apply_qmd_prefetch, calc_smem_target_cfg, lmem_high_size, max_smem_bytes_for_boot0,
    sass_version_for_boot0, smem_cfg_for_bytes, unpack_regs,
};

const GCL_PG: u64 = 4096;
const GCL_CB_MAX_BYTES: u32 = 65_536;
const GCL_BATCH_SLOTS: usize = 64;
const GCL_CB_SLOT_PAGES: u64 = 2;
const GCL_CB_SLOT_WORDS: usize = (GCL_CB_SLOT_PAGES as usize * GCL_PG as usize) / 4;
const GCL_QMD_SLOT_WORDS: usize = (GCL_PG as usize) / 4;
const GCL_CTRL_EXT_PDE1: usize = 508;
const GCL_CODE_ARENA_PDE0_BASE: usize = 3;
const GCL_CODE_ARENA_CHUNKS: usize = 64;
const GCL_CODE_ARENA_STAGE_PDE0: usize = GCL_CODE_ARENA_PDE0_BASE + GCL_CODE_ARENA_CHUNKS;
const GCL_GRAPH_ARENA_PDE0_BASE: usize = GCL_CODE_ARENA_STAGE_PDE0 + 1;
const GCL_GRAPH_ARENA_MAX_CHUNKS: usize = 64;
const GCL_CB2_PAGES: usize = 16;
const GCL_CB3_PAGES: usize = 16;
const GCL_CB4_PAGES: usize = 16;
const GCL_TEX_POOL_PAGES: usize = 16;
const GCL_CB3_MAX_BYTES: u64 = (GCL_CB3_PAGES as u64) * GCL_PG;
const GCL_CB4_MAX_BYTES: u64 = (GCL_CB4_PAGES as u64) * GCL_PG;

/// QMD hardware version encoded as `(major << 8) | minor`.
pub const QMD_VER_V2_02: u32 = 0x0202;
pub const QMD_VER_V3_00: u32 = 0x0300;
pub const QMD_VER_V4_00: u32 = 0x0400;
pub const QMD_VER_V4_01: u32 = 0x0401;

#[inline]
const fn chip_id(boot0: u32) -> u32 {
    (boot0 >> 20) & 0x1FF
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
fn set_u64(buf: &mut [u64], idx: usize, val: u64) {
    if let Some(slot) = buf.get_mut(idx) {
        *slot = val;
    }
}

#[inline]
fn slice_byte_bounds_ok<T>(len: usize) -> bool {
    len.checked_mul(core::mem::size_of::<T>())
        .is_some_and(|b| b <= isize::MAX as usize)
}

/// Determine hardware QMD `(major << 8) | minor` version from `NV_PMC_BOOT_0`.
///
/// - Turing (`0x160..=0x16F`): QMD v2.02 (`0x0202`)
/// - Ampere (`0x170..=0x17F`) & Ada (`0x190..=0x19F`): QMD v3.00 (`0x0300`)
/// - Hopper (`0x180..=0x18F`) & Blackwell DC (`0x1A0..=0x1AF`): QMD v4.00 (`0x0400`)
/// - Blackwell GB20x (`0x1B0..=0x1BF`): QMD v4.01 (`0x0401`)
/// - Fallback / unknown: QMD v3.00 (`0x0300`)
pub const fn qmd_version_for_boot0(boot0: u32) -> u32 {
    let chip = chip_id(boot0);
    if chip >= 0x160 && chip <= 0x16F {
        QMD_VER_V2_02
    } else if (chip >= 0x180 && chip <= 0x18F) || (chip >= 0x1A0 && chip <= 0x1AF) {
        QMD_VER_V4_00
    } else if chip >= 0x1B0 && chip <= 0x1BF {
        QMD_VER_V4_01
    } else {
        QMD_VER_V3_00
    }
}

/// Encodes word 18 version/block-x header: `(major << 4) | (minor & 0xF) | (bx << 16)`.
#[inline]
const fn qmd_word18(ver: u32, bx: u32) -> u32 {
    let major = (ver >> 8) & 0xF;
    let minor = ver & 0xF;
    (major << 4) | minor | (bx << 16)
}

/// Universal QMD v2.02 / v3.00 / v4.00+ packet builder.
///
/// On Ampere/Ada (QMD v3.00), output words `[0..64]` are **bit-for-bit identical**
/// to `qmd_graph::build_qmd_node`.
/// On Turing (QMD v2.02), writes `QMD_MAJOR_VERSION=2, QMD_VERSION=2`, packs
/// 16-bit `CTA_RASTER_HEIGHT | (CTA_RASTER_DEPTH << 16)` in word 13, and writes
/// `PROGRAM_OFFSET` in word 8 alongside 64-bit program address words 48..49.
/// On Hopper/Blackwell (QMD v4.00/v4.01), writes `QMD_MAJOR_VERSION=4, QMD_VERSION=minor`,
/// 32-bit `CTA_RASTER_{WIDTH,HEIGHT,DEPTH}`, 64-bit `PROGRAM_ADDRESS`, SM90/SM100/SM120
/// SASS version, and default 1x1x1 cluster dimension in word 52.
pub fn build_qmd_universal(qmd: &mut [u32], spec: &QmdNodeSpec) -> bool {
    if qmd.len() < 64 {
        return false;
    }
    let mut i = 0usize;
    while i < 64 {
        set_u32(qmd, i, 0);
        i += 1;
    }

    let ver = qmd_version_for_boot0(spec.boot0);
    let is_v2 = ver == QMD_VER_V2_02;
    let is_v4 = (ver >> 8) >= 4;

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

    set_u32(qmd, 4, (1u32 << 6) | ((spec.dep_cnt & 0xFFFF) << 14));
    set_u32(qmd, 5, spec.qmd5);
    let qmd11 = (if spec.is_last_batch != 0 {
        1u32 << 16
    } else {
        0
    }) | (1u32 << 26);
    set_u32(qmd, 11, qmd11);

    set_u32(qmd, 12, gx);
    if is_v2 {
        // Turing QMD v2.02 packs 16-bit CTA_RASTER_HEIGHT (lo16) and CTA_RASTER_DEPTH (hi16) in word 13.
        let gy16 = if gy > 0xFFFF { 0xFFFF } else { gy };
        let gz16 = if gz > 0xFFFF { 0xFFFF } else { gz };
        set_u32(qmd, 13, (gy16 & 0xFFFF) | ((gz16 & 0xFFFF) << 16));
        set_u32(qmd, 14, 0);
    } else {
        set_u32(qmd, 13, gy);
        set_u32(qmd, 14, gz);
    }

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
    set_u32(qmd, 18, qmd_word18(ver, bx));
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
        ((spec.cb0_va >> 32) as u32) | (1u32 << 18) | ((spec.cb0_size >> 4) << 19),
    );

    if spec.cb2_va != 0 && spec.cb2_bytes > 0 && spec.cb2_bytes <= GCL_CB_MAX_BYTES {
        let units = spec.cb2_bytes.saturating_add(15) >> 4;
        let inv = if spec.cb2_inv != 0 { 1u32 << 18 } else { 0 };
        qmd20 |= 1u32 << 2;
        set_u32(qmd, 36, spec.cb2_va as u32);
        set_u32(qmd, 37, ((spec.cb2_va >> 32) as u32) | inv | (units << 19));
    }
    if spec.cb3_va != 0 && spec.cb3_bytes > 0 && spec.cb3_bytes <= GCL_CB_MAX_BYTES {
        let units = spec.cb3_bytes.saturating_add(15) >> 4;
        let inv = if spec.cb3_inv != 0 { 1u32 << 18 } else { 0 };
        qmd20 |= 1u32 << 3;
        set_u32(qmd, 38, spec.cb3_va as u32);
        set_u32(qmd, 39, ((spec.cb3_va >> 32) as u32) | inv | (units << 19));
    }
    if spec.cb4_va != 0 && spec.cb4_bytes > 0 && spec.cb4_bytes <= GCL_CB_MAX_BYTES {
        let units = spec.cb4_bytes.saturating_add(15) >> 4;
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
    if is_v2 {
        // Turing QMD v2.02 uses 32-bit PROGRAM_OFFSET in word 8 (no v3 prefetch field).
        set_u32(qmd, 8, spec.code_va as u32);
    } else {
        apply_qmd_prefetch(qmd, spec.code_va, spec.code_bytes);
    }
    if is_v4 {
        // Hopper/Blackwell QMD v4.00+ default 1x1x1 cluster dimension (X=1, Y=1, Z=1).
        set_u32(qmd, 52, 1u32 | (1u32 << 8) | (1u32 << 16));
    }
    true
}

/// Universal in-place QMD slot-0 patcher for Turing (v2.02), Ampere/Ada (v3.00),
/// and Hopper/Blackwell (v4.00+). Bit-for-bit identical to `patch_qmd_fast0` on v3.00.
pub fn patch_qmd_fast0_universal(qmd: &mut [u32], spec: &QmdFastPatchSpec) -> bool {
    if qmd.len() < 51 {
        return false;
    }
    let ver = qmd_version_for_boot0(spec.boot0);
    let is_v2 = ver == QMD_VER_V2_02;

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
    if is_v2 {
        let gy16 = if gy > 0xFFFF { 0xFFFF } else { gy };
        let gz16 = if gz > 0xFFFF { 0xFFFF } else { gz };
        set_u32(qmd, 13, (gy16 & 0xFFFF) | ((gz16 & 0xFFFF) << 16));
        set_u32(qmd, 14, 0);
    } else {
        set_u32(qmd, 13, gy);
        set_u32(qmd, 14, gz);
    }
    set_u32(
        qmd,
        17,
        (smem_aligned & 0x3_FFFF) | (smem_cfg << 18) | (max_smem_cfg << 25),
    );
    set_u32(qmd, 18, qmd_word18(ver, bx));
    set_u32(qmd, 19, by | (bz << 16));
    let mut qmd20 = 1u32 | (regs << 8) | (target_smem_cfg << 17);
    set_u32(qmd, 50, lmem_aligned & 0x00FF_FFFF);
    set_u32(qmd, 26, spec.tag);

    if spec.cb3_bytes > 0 && spec.cb3_bytes <= GCL_CB_MAX_BYTES {
        let c3_units = spec.cb3_bytes.saturating_add(15) >> 4;
        qmd20 |= 1u32 << 3;
        set_u32(qmd, 38, spec.cb3_va as u32);
        set_u32(
            qmd,
            39,
            ((spec.cb3_va >> 32) as u32) | (1u32 << 18) | (c3_units << 19),
        );
    }
    if spec.cb4_bytes > 0 && spec.cb4_bytes <= GCL_CB_MAX_BYTES {
        let c4_units = spec.cb4_bytes.saturating_add(15) >> 4;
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

/// Universal in-place CB0 + QMD patcher for `GclHwFastLaunch` across v2/v3/v4.
#[allow(clippy::too_many_arguments)]
pub fn patch_fast_launch_universal(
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
    let ver = qmd_version_for_boot0(boot0);
    let is_v2 = ver == QMD_VER_V2_02;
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
        set_u32(qmd, 18, qmd_word18(ver, bx));
        set_u32(qmd, 19, by | (bz << 16));
    }
    if get_u32(cb, 3) != gx || get_u32(cb, 4) != gy || get_u32(cb, 5) != gz {
        set_u32(cb, 3, gx);
        set_u32(cb, 4, gy);
        set_u32(cb, 5, gz);
        set_u32(qmd, 12, gx);
        if is_v2 {
            let gy16 = if gy > 0xFFFF { 0xFFFF } else { gy };
            let gz16 = if gz > 0xFFFF { 0xFFFF } else { gz };
            set_u32(qmd, 13, (gy16 & 0xFFFF) | ((gz16 & 0xFFFF) << 16));
            set_u32(qmd, 14, 0);
        } else {
            set_u32(qmd, 13, gy);
            set_u32(qmd, 14, gz);
        }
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

/* ===================== Batch Kernel Packing (GclExecutePendingKernel) ===================== */

/// Context for packing a batch of `1..=64` kernel launches into CB0 + QMD ring slots.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GclQmdBatchCtx {
    pub ctrl_va_base: u64,
    pub code_ext_va: u64,
    pub cb2_ext_va: u64,
    pub cb3_ext_va: u64,
    pub cb4_ext_va: u64,
    pub last_code_va: u64,
    pub boot0: u32,
    pub count: u32,
    pub slot_base: u32,
    pub bank: u32,
    pub use_meta: u32,
    pub code_changed: u32,
    pub data_dirty: u32,
    pub qmd0_init: u32,
    pub tag: u32,
    pub pending_code_bytes: u32,
    pub pending_cb2_bytes: u32,
    pub last_cb2_bytes: u32,
    pub cb3_bytes: u32,
    pub cb4_bytes: u32,
    pub has_pending_cb2: u32,
    pub _pad: u32,
}

const _: () = {
    assert!(core::mem::size_of::<GclQmdBatchCtx>() == 112);
};

#[inline]
fn copy_params_into_cb0(cb_slice: &mut [u32], params: &[u8; 4096], param_bytes: u32) {
    let pbytes = param_bytes as usize;
    if pbytes == 0 || pbytes > GCL_MAX_PARAM_BYTES as usize {
        return;
    }
    let mut off = 0usize;
    let mut widx = (GCL_CB0_HDR_BYTES as usize) / 4;
    while off + 4 <= pbytes {
        let b0 = params.get(off).copied().unwrap_or(0);
        let b1 = params.get(off + 1).copied().unwrap_or(0);
        let b2 = params.get(off + 2).copied().unwrap_or(0);
        let b3 = params.get(off + 3).copied().unwrap_or(0);
        set_u32(cb_slice, widx, u32::from_le_bytes([b0, b1, b2, b3]));
        off += 4;
        widx += 1;
    }
    if off < pbytes {
        let mut tail = [0u8; 4];
        let mut t = 0usize;
        while off + t < pbytes && t < 4 {
            tail[t] = params.get(off + t).copied().unwrap_or(0);
            t += 1;
        }
        set_u32(cb_slice, widx, u32::from_le_bytes(tail));
    }
}

/// Packs all `ctx.count` launches in a single panic-free Rust pass into the CB0 and QMD rings.
pub fn pack_batch_launches(
    ctx: &GclQmdBatchCtx,
    items: &[GclLaunchEx],
    metas: Option<&[GclBatchMeta]>,
    cb_ring: &mut [u32],
    qmd_ring: &mut [u32],
) -> bool {
    let count = ctx.count as usize;
    let slot_base = ctx.slot_base as usize;
    let use_meta = ctx.use_meta != 0;
    if count == 0 || count > GCL_BATCH_SLOTS || slot_base.saturating_add(count) > GCL_BATCH_SLOTS {
        return false;
    }
    if items.len() < count {
        return false;
    }
    if use_meta && metas.is_none_or(|m| m.len() < count) {
        return false;
    }

    let va_sem = ctx.ctrl_va_base.wrapping_add(12 * GCL_PG);
    let mut s = 0usize;
    while s < count {
        let Some(l) = items.get(s) else {
            return false;
        };
        let meta_opt = if use_meta {
            metas.and_then(|m| m.get(s))
        } else {
            None
        };
        let slot = slot_base + s;
        let va_cb = ctx
            .ctrl_va_base
            .wrapping_add((16u64 + (slot as u64) * GCL_CB_SLOT_PAGES) * GCL_PG);

        let cb_start = slot.saturating_mul(GCL_CB_SLOT_WORDS);
        let cb_end = cb_start.saturating_add(GCL_CB_SLOT_WORDS);
        let Some(cb_slice) = cb_ring.get_mut(cb_start..cb_end) else {
            return false;
        };
        let hdr_words = (GCL_CB0_HDR_BYTES as usize) / 4;
        if let Some(cb_hdr) = cb_slice.get_mut(..hdr_words) {
            if !fill_cb0_header(cb_hdr, l.block, l.grid, va_cb) {
                return false;
            }
        } else {
            return false;
        }
        copy_params_into_cb0(cb_slice, &l.params, l.param_bytes);

        let qmd_start = slot.saturating_mul(GCL_QMD_SLOT_WORDS);
        let qmd_end = qmd_start.saturating_add(64);
        let Some(qmd_slice) = qmd_ring.get_mut(qmd_start..qmd_end) else {
            return false;
        };

        let fast_qmd0 = ctx.bank == 0
            && count == 1
            && s == 0
            && ctx.qmd0_init != 0
            && l.lmem_bytes == 0
            && if !use_meta {
                ctx.code_changed == 0
            } else if let Some(m0) = meta_opt {
                m0.cb2_va == 0
                    && ctx.last_cb2_bytes == 0
                    && ctx.last_code_va != 0
                    && ctx.last_code_va == m0.code_va
            } else {
                false
            };

        let qmd5 = gcl_rs_pkt_qmd_select_qmd5(
            u32::from(s == 0),
            u32::from(ctx.data_dirty != 0),
            u32::from(use_meta),
            u32::from(ctx.code_changed != 0),
        );

        let (cb3_va, cb3_bytes) = if let Some(m) = meta_opt
            && m.cb3_va != 0
            && m.cb3_bytes != 0
        {
            (m.cb3_va, m.cb3_bytes)
        } else {
            (ctx.cb3_ext_va, ctx.cb3_bytes)
        };
        let (cb4_va, cb4_bytes) = if let Some(m) = meta_opt
            && m.cb4_va != 0
            && m.cb4_bytes != 0
        {
            (m.cb4_va, m.cb4_bytes)
        } else {
            (ctx.cb4_ext_va, ctx.cb4_bytes)
        };

        if !fast_qmd0 {
            let is_last = s + 1 == count;
            let (code_va, code_bytes) = if let Some(m) = meta_opt {
                (m.code_va, m.code_bytes)
            } else {
                (ctx.code_ext_va, ctx.pending_code_bytes)
            };
            let (cb2_va, cb2_bytes, cb2_inv) = if let Some(m) = meta_opt {
                if m.cb2_va != 0 && m.cb2_bytes > 0 && m.cb2_bytes <= GCL_CB_MAX_BYTES {
                    (m.cb2_va, m.cb2_bytes, 1u32)
                } else {
                    (0u64, 0u32, 0u32)
                }
            } else if ctx.has_pending_cb2 != 0
                && ctx.pending_cb2_bytes > 0
                && ctx.pending_cb2_bytes <= GCL_CB_MAX_BYTES
            {
                (ctx.cb2_ext_va, ctx.pending_cb2_bytes, 1u32)
            } else {
                (0u64, 0u32, 0u32)
            };

            let spec = QmdNodeSpec {
                block: l.block,
                grid: l.grid,
                shared_bytes: l.shared_bytes,
                regs_packed: l.regs,
                lmem_bytes: l.lmem_bytes,
                boot0: ctx.boot0,
                cb0_va: va_cb,
                cb0_size: GCL_CB0_HDR_BYTES + GCL_MAX_PARAM_BYTES,
                qmd5,
                code_va,
                code_bytes,
                is_last_batch: u32::from(is_last),
                dep_cnt: 0,
                dep_action: if !is_last { 1 } else { 0 },
                next_qmd_va: if !is_last {
                    ctx.ctrl_va_base
                        .wrapping_add((144u64 + (slot as u64) + 1) * GCL_PG)
                } else {
                    0
                },
                sem_va: if is_last { va_sem } else { 0 },
                sem_val: if is_last { ctx.tag } else { 0 },
                sem_release_wfi: u32::from(is_last),
                cb2_va,
                cb2_bytes,
                cb2_inv,
                cb3_va,
                cb3_bytes,
                cb3_inv: 1,
                cb4_va,
                cb4_bytes,
                cb4_inv: 1,
                pad: 0,
            };
            if !build_qmd_universal(qmd_slice, &spec) {
                return false;
            }
        } else {
            let fp = QmdFastPatchSpec {
                block: l.block,
                grid: l.grid,
                shared_bytes: l.shared_bytes,
                regs_packed: l.regs,
                lmem_bytes: l.lmem_bytes,
                boot0: ctx.boot0,
                qmd5,
                tag: ctx.tag,
                cb3_va,
                cb3_bytes,
                cb4_bytes,
                cb4_va,
            };
            if !patch_qmd_fast0_universal(qmd_slice, &fp) {
                return false;
            }
        }
        s += 1;
    }
    true
}

/* ===================== Graph Exec GPFIFO & Pushbuffer Emitter ===================== */

/// Input for emitting graph-execution pushbuffer words and GPFIFO ring entries.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GclGraphExecEmitIn {
    pub va_slot: u64,
    pub va_sem: u64,
    pub va_ce2_sem: u64,
    pub start_qmd_va: u64,
    pub push_va: u64,
    pub lmem_va: u64,
    pub lmem_per_tpc: u64,
    pub tsc_va: u64,
    pub tic_va: u64,
    pub is_dag: u32,
    pub use_vram_push: u32,
    pub need_prev_wait: u32,
    pub prev_tag: u32,
    pub tag: u32,
    pub need_ce2_acq: u32,
    pub ce2_tag: u32,
    pub need_state: u32,
    pub compute_class: u32,
    pub has_tex_pool: u32,
    pub push_words: u32,
    pub cur_put: u32,
    pub lmem_max_sm_count: u32,
}

const _: () = {
    assert!(core::mem::size_of::<GclGraphExecEmitIn>() == 128);
};

#[inline]
fn ring_push_entry(ring: &mut [u64], put: u32, va: u64, words: u32, flags: u32) -> u32 {
    let idx = (put & 511) as usize;
    set_u64(ring, idx, gcl_rs_pkt_gpfifo_entry(va, words, flags));
    (put.wrapping_add(1)) & 511
}

/// Emits `gslot` pushbuffer words and pushes GPFIFO entries into `ring[0..512]`
/// for both linear and DAG prebuilt graphs.
///
/// Returns `(new_put, emitted_channel_state)`.
pub fn emit_graph_exec_gpfifo(
    inp: &GclGraphExecEmitIn,
    gslot: &mut [u32],
    ring: &mut [u64],
) -> Option<(u32, bool)> {
    if gslot.len() < 64 || ring.len() < 512 {
        return None;
    }
    let mut next_put = inp.cur_put;
    let mut emitted_state = false;

    if inp.is_dag == 0 {
        let mut pre_nw = 0usize;
        if inp.need_prev_wait != 0 {
            let sub = gslot.get_mut(..6)?;
            pre_nw = emit_sem_execute(sub, inp.va_sem, inp.prev_tag, 0x0000_0003) as usize;
        }
        let tail = gslot.get_mut(pre_nw..)?;
        let cnw = unsafe {
            gcl_hw_emit_compute_push_ex(
                tail.as_mut_ptr(),
                tail.len(),
                inp.need_ce2_acq,
                inp.va_ce2_sem,
                inp.ce2_tag,
                inp.need_state,
                inp.compute_class,
                inp.lmem_va,
                inp.lmem_per_tpc,
                inp.lmem_max_sm_count,
                inp.has_tex_pool,
                inp.tsc_va,
                inp.tic_va,
                inp.start_qmd_va,
            )
        } as usize;
        if inp.need_state != 0 {
            emitted_state = true;
        }
        let mut gnw = pre_nw.saturating_add(cnw);
        let rel_slice = gslot.get_mut(gnw..gnw.saturating_add(6))?;
        let rnw = emit_sem_execute(rel_slice, inp.va_sem, inp.tag, 0x0010_0001) as usize;
        gnw = gnw.saturating_add(rnw);
        next_put = ring_push_entry(ring, next_put, inp.va_slot, gnw as u32, 0);
    } else {
        if inp.need_prev_wait != 0 {
            let sub = gslot.get_mut(16..22)?;
            emit_sem_execute(sub, inp.va_sem, inp.prev_tag, 0x0000_0003);
            next_put = ring_push_entry(ring, next_put, inp.va_slot.wrapping_add(64), 6, 0);
        }
        if inp.need_ce2_acq != 0 {
            let sub = gslot.get_mut(0..6)?;
            emit_sem_execute(sub, inp.va_ce2_sem, inp.ce2_tag, 0x0000_1003);
            next_put = ring_push_entry(ring, next_put, inp.va_slot, 6, 0);
        }
        if inp.use_vram_push != 0 && inp.need_state != 0 {
            let sub = gslot.get_mut(24..56)?;
            let snw = unsafe {
                gcl_hw_emit_channel_state_ex(
                    sub.as_mut_ptr(),
                    sub.len(),
                    inp.compute_class,
                    inp.lmem_va,
                    inp.lmem_per_tpc,
                    inp.lmem_max_sm_count,
                    inp.has_tex_pool,
                    inp.tsc_va,
                    inp.tic_va,
                )
            };
            emitted_state = true;
            if snw > 0 {
                next_put = ring_push_entry(ring, next_put, inp.va_slot.wrapping_add(96), snw, 0);
            }
        }
        next_put = ring_push_entry(ring, next_put, inp.push_va, inp.push_words, 0);
        let rel_slice = gslot.get_mut(8..14)?;
        emit_sem_execute(rel_slice, inp.va_sem, inp.tag, 0x0010_0001);
        next_put = ring_push_entry(ring, next_put, inp.va_slot.wrapping_add(32), 6, 0);
    }
    Some((next_put, emitted_state))
}

/* ===================== Code Arena Allocator & Staging Slice Planner ===================== */

/// Result of planning a CodeArena allocation (VRAM-backed or SysMem-backed).
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct GclCodeArenaPlan {
    pub out_code_va: u64,
    pub out_cb2_va: u64,
    pub dst_base_va: u64,
    pub text_aligned: u32,
    pub c2_aligned: u32,
    pub need: u32,
    pub alloc_chunk: u32,
    pub alloc_off: u32,
    pub next_chunk: u32,
    pub next_off: u32,
    pub valid: u32,
}

const _: () = {
    assert!(core::mem::size_of::<GclCodeArenaPlan>() == 56);
};

/// Plans a 256-byte-aligned allocation in the resident CodeArena.
#[allow(clippy::too_many_arguments)]
pub fn plan_code_arena_alloc(
    text_len: u32,
    c2_len: u32,
    cur_chunk: u32,
    cur_off: u32,
    max_chunks: u32,
    chunk_bytes: u32,
    max_need_bytes: u32,
    vram_backed: bool,
    code_arena_va_base: u64,
) -> Option<GclCodeArenaPlan> {
    if text_len == 0 || max_chunks == 0 || chunk_bytes < 4096 {
        return None;
    }
    let text_aligned = text_len.checked_add(255)? & !255;
    let c2_aligned = c2_len.checked_add(255)? & !255;
    let need = text_aligned.checked_add(c2_aligned)?;
    if need > max_need_bytes {
        return None;
    }

    if vram_backed {
        let total_limit = (max_chunks as u64)
            .checked_mul(chunk_bytes as u64)?
            .checked_sub(4096)?;
        let cur_abs = (cur_chunk as u64)
            .checked_mul(chunk_bytes as u64)?
            .checked_add(cur_off as u64)?;
        let end_abs = cur_abs.checked_add(need as u64)?;
        if end_abs > total_limit {
            return None;
        }
        let dst_base_va = code_arena_va_base.wrapping_add(cur_abs);
        let out_cb2_va = if c2_len > 0 {
            dst_base_va.wrapping_add(text_aligned as u64)
        } else {
            0
        };
        let chunk_u64 = chunk_bytes as u64;
        return Some(GclCodeArenaPlan {
            out_code_va: dst_base_va,
            out_cb2_va,
            dst_base_va,
            text_aligned,
            c2_aligned,
            need,
            alloc_chunk: cur_chunk,
            alloc_off: cur_off,
            next_chunk: (end_abs / chunk_u64) as u32,
            next_off: (end_abs % chunk_u64) as u32,
            valid: 1,
        });
    }

    if need > chunk_bytes {
        return None;
    }
    let mut c = cur_chunk;
    let mut off = cur_off;
    while c < max_chunks {
        let chunk_limit = if c + 1 == max_chunks {
            chunk_bytes - 4096
        } else {
            chunk_bytes
        };
        if off.checked_add(need).is_some_and(|e| e <= chunk_limit) {
            let base_va = code_arena_va_base.wrapping_add((c as u64) * (chunk_bytes as u64));
            let out_code_va = base_va.wrapping_add(off as u64);
            let out_cb2_va = if c2_len > 0 {
                out_code_va.wrapping_add(text_aligned as u64)
            } else {
                0
            };
            return Some(GclCodeArenaPlan {
                out_code_va,
                out_cb2_va,
                dst_base_va: out_code_va,
                text_aligned,
                c2_aligned,
                need,
                alloc_chunk: c,
                alloc_off: off,
                next_chunk: c,
                next_off: off + need,
                valid: 1,
            });
        }
        c += 1;
        off = 0;
    }
    None
}

#[inline]
fn copy_bytes_exact(dst: &mut [u8], src: &[u8]) -> bool {
    if dst.len() != src.len() {
        return false;
    }
    let len = src.len();
    if len > 0 {
        // SAFETY: `dst` and `src` are valid non-overlapping slices of identical length `len`.
        unsafe {
            core::ptr::copy_nonoverlapping(src.as_ptr(), dst.as_mut_ptr(), len);
        }
    }
    true
}

/// Zeroes `dst[0..step]` and copies the corresponding slice of `code` (`text` + aligned `c2`).
pub fn stage_code_arena_slice(
    code: &[u8],
    text_len: usize,
    c2_len: usize,
    text_aligned: usize,
    copied: usize,
    step: usize,
    dst: &mut [u8],
) -> bool {
    if step == 0 || dst.len() < step || code.len() < text_len.saturating_add(c2_len) {
        return false;
    }
    if let Some(d) = dst.get_mut(..step) {
        // SAFETY: `d` is valid for `step` writable bytes.
        unsafe {
            core::ptr::write_bytes(d.as_mut_ptr(), 0, step);
        }
    } else {
        return false;
    }
    if copied < text_len {
        let n = (text_len - copied).min(step);
        if let (Some(src), Some(out)) = (code.get(copied..copied + n), dst.get_mut(..n)) {
            if !copy_bytes_exact(out, src) {
                return false;
            }
        } else {
            return false;
        }
    }
    let c2_end = text_aligned.saturating_add(c2_len);
    let win_end = copied.saturating_add(step);
    if c2_len > 0 && win_end > text_aligned && copied < c2_end {
        let s0 = copied.max(text_aligned);
        let s1 = win_end.min(c2_end);
        let len = s1.saturating_sub(s0);
        let src_off = text_len.saturating_add(s0.saturating_sub(text_aligned));
        let dst_off = s0.saturating_sub(copied);
        if let (Some(src), Some(out)) = (
            code.get(src_off..src_off.saturating_add(len)),
            dst.get_mut(dst_off..dst_off.saturating_add(len)),
        ) {
            if !copy_bytes_exact(out, src) {
                return false;
            }
        } else {
            return false;
        }
    }
    true
}

/* ===================== Control & Arena Page Table Populators ===================== */

/// Physical addresses required to populate the static control VA space in `GclInstallUserVaspace`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GclCtrlPtPaIn {
    pub image_pa: u64,
    pub gr_pa: u64,
    pub ce2_ring_pa: u64,
    pub nvdec_ring_pa: u64,
    pub nvenc_ring_pa: u64,
    pub user_pt0_pa: u64,
    pub sem_pa: u64,
    pub cb_pa: u64,
    pub qmd_pa: u64,
    pub push_pa: u64,
    pub ctrl_ext_pde0_pa: u64,
    pub ctrl_ext_pt0_pa: u64,
    pub ctrl_ext_pt1_pa: u64,
    pub ctrl_ext_pt2_pa: u64,
    pub code_pa: u64,
    pub cb2_pa: u64,
    pub cb3_pa: u64,
    pub cb4_pa: u64,
    pub tex_pool_pa: u64,
}

const _: () = {
    assert!(core::mem::size_of::<GclCtrlPtPaIn>() == 152);
};

/// Populates PDE3/PDE2/PDE1/PDE0/PTW/PT0 and CtrlExt PDE0/PT0/PT1/PT2 tables.
pub fn fill_ctrl_pagetables(
    inp: &GclCtrlPtPaIn,
    image_u64: &mut [u64],
    pt0: &mut [u64],
    epde0: &mut [u64],
    ept0: &mut [u64],
    ept1: &mut [u64],
    ept2: &mut [u64],
) -> bool {
    // ImageBuf holds at least 5 x 4 KiB pages (2560 u64s) for pde3, pde2, pde1, pde0, ptw.
    if image_u64.len() < 5 * 512
        || pt0.len() < 512
        || epde0.len() < 512
        || ept0.len() < 512
        || ept1.len() < 512
        || ept2.len() < 512
    {
        return false;
    }
    let va_win: u64 = 0x80_4020_0000;
    let p0 = (va_win >> 47) as usize;
    let p1 = ((va_win >> 38) & 511) as usize;
    let p2 = ((va_win >> 29) & 511) as usize;
    let gr_p2 = ((0x80_6000_0000u64 >> 29) & 511) as usize;

    // PDE3 @ page 0, PDE2 @ page 1, PDE1 @ page 2, PDE0 @ page 3, PTW @ page 4
    set_u64(image_u64, p0, gcl_mmu_pde_sys(inp.image_pa + GCL_PG));
    set_u64(image_u64, 512 + p1, gcl_mmu_pde_sys(inp.image_pa + 2 * GCL_PG));
    set_u64(
        image_u64,
        1024 + p2,
        gcl_mmu_pde_sys(inp.image_pa + 3 * GCL_PG),
    );
    set_u64(image_u64, 1024 + gr_p2, gcl_mmu_pde_sys(inp.gr_pa));
    set_u64(
        image_u64,
        1024 + GCL_CTRL_EXT_PDE1,
        gcl_mmu_pde_sys(inp.ctrl_ext_pde0_pa),
    );

    // PDE0: slot 1 -> PTW (GPFIFO rings), slot 2 -> UserPts[0]
    set_u64(
        image_u64,
        1536 + 3,
        gcl_mmu_pde_sys(inp.image_pa + 4 * GCL_PG),
    );
    set_u64(image_u64, 1536 + 5, gcl_mmu_pde_sys(inp.user_pt0_pa));

    // PTW: slot 1 -> GR0 ring, slot 2 -> CE2, slot 3 -> NVDEC, slot 4 -> NVENC
    set_u64(
        image_u64,
        2048 + 1,
        gcl_mmu_pte_sys(inp.image_pa + 5 * GCL_PG),
    );
    if inp.ce2_ring_pa != 0 {
        set_u64(image_u64, 2048 + 2, gcl_mmu_pte_sys(inp.ce2_ring_pa));
    }
    if inp.nvdec_ring_pa != 0 {
        set_u64(image_u64, 2048 + 3, gcl_mmu_pte_sys(inp.nvdec_ring_pa));
    }
    if inp.nvenc_ring_pa != 0 {
        set_u64(image_u64, 2048 + 4, gcl_mmu_pte_sys(inp.nvenc_ring_pa));
    }

    // PT[0]: semaphore + 64 batch slots (CB0 8 KiB, QMD 4 KiB, Push 4 KiB)
    set_u64(pt0, 12, gcl_mmu_pte_sys(inp.sem_pa));
    let mut i = 0usize;
    while i < GCL_BATCH_SLOTS {
        let cb_p = (i as u64) * 2;
        set_u64(pt0, 16 + i * 2, gcl_mmu_pte_sys(inp.cb_pa + cb_p * GCL_PG));
        set_u64(
            pt0,
            16 + i * 2 + 1,
            gcl_mmu_pte_sys(inp.cb_pa + (cb_p + 1) * GCL_PG),
        );
        set_u64(
            pt0,
            144 + i,
            gcl_mmu_pte_sys(inp.qmd_pa + (i as u64) * GCL_PG),
        );
        set_u64(
            pt0,
            208 + i,
            gcl_mmu_pte_sys(inp.push_pa + (i as u64) * GCL_PG),
        );
        i += 1;
    }

    // CtrlExt PDE0 + PT0/PT1 (4 MiB code) + PT2 (CB2/CB3/CB4/TexPool)
    set_u64(epde0, 1, gcl_mmu_pde_sys(inp.ctrl_ext_pt0_pa));
    set_u64(epde0, 3, gcl_mmu_pde_sys(inp.ctrl_ext_pt1_pa));
    set_u64(epde0, 5, gcl_mmu_pde_sys(inp.ctrl_ext_pt2_pa));
    i = 0;
    while i < 512 {
        set_u64(ept0, i, gcl_mmu_pte_sys(inp.code_pa + (i as u64) * GCL_PG));
        set_u64(
            ept1,
            i,
            gcl_mmu_pte_sys(inp.code_pa + ((512 + i) as u64) * GCL_PG),
        );
        i += 1;
    }
    i = 0;
    while i < GCL_CB2_PAGES {
        set_u64(ept2, i, gcl_mmu_pte_sys(inp.cb2_pa + (i as u64) * GCL_PG));
        i += 1;
    }
    i = 0;
    while i < GCL_CB3_PAGES {
        set_u64(
            ept2,
            16 + i,
            gcl_mmu_pte_sys(inp.cb3_pa + (i as u64) * GCL_PG),
        );
        i += 1;
    }
    i = 0;
    while i < GCL_CB4_PAGES {
        set_u64(
            ept2,
            32 + i,
            gcl_mmu_pte_sys(inp.cb4_pa + (i as u64) * GCL_PG),
        );
        i += 1;
    }
    if inp.tex_pool_pa != 0 {
        i = 0;
        while i < GCL_TEX_POOL_PAGES {
            set_u64(
                ept2,
                64 + i,
                gcl_mmu_pte_sys(inp.tex_pool_pa + (i as u64) * GCL_PG),
            );
            i += 1;
        }
    }
    true
}

/// Populates 2 MiB huge-page VRAM arena PDE0 leaves (CodeArena + GraphArena),
/// the 2 MiB SysMem staging PT, and VRAM-backed CB3/CB4/CopyCode PTEs.
#[allow(clippy::too_many_arguments)]
pub fn fill_arena_pagetables(
    epde0: &mut [u64],
    spt: &mut [u64],
    ept2: Option<&mut [u64]>,
    stage_pt_pa: u64,
    stage_buf_pa: u64,
    code_arena_vid_pa: u64,
    code_max_chunks: u32,
    graph_arena_vid_pa: u64,
    graph_chunks: u32,
    cb_vid_pa: u64,
) -> bool {
    if epde0.len() < 512 || spt.len() < 512 {
        return false;
    }
    let code_n = (code_max_chunks as usize).min(GCL_CODE_ARENA_CHUNKS);
    let graph_n = (graph_chunks as usize).min(GCL_GRAPH_ARENA_MAX_CHUNKS);

    set_u64(
        epde0,
        GCL_CODE_ARENA_STAGE_PDE0 * 2 + 1,
        gcl_mmu_pde_sys(stage_pt_pa),
    );
    let mut i = 0usize;
    while i < 512 {
        set_u64(
            spt,
            i,
            gcl_mmu_pte_sys(stage_buf_pa + (i as u64) * GCL_PG),
        );
        i += 1;
    }
    i = 0;
    while i < code_n {
        let pa = code_arena_vid_pa + (i as u64) * 0x20_0000;
        let idx = (GCL_CODE_ARENA_PDE0_BASE + i) * 2;
        set_u64(epde0, idx, gcl_mmu_pte_vid(pa));
        set_u64(epde0, idx + 1, 0);
        i += 1;
    }
    i = 0;
    while i < graph_n {
        let pa = graph_arena_vid_pa + (i as u64) * 0x20_0000;
        let idx = (GCL_GRAPH_ARENA_PDE0_BASE + i) * 2;
        set_u64(epde0, idx, gcl_mmu_pte_vid(pa));
        set_u64(epde0, idx + 1, 0);
        i += 1;
    }
    if let Some(t2) = ept2
        && t2.len() >= 64
    {
        i = 0;
        while i < GCL_CB3_PAGES {
            set_u64(t2, 16 + i, gcl_mmu_pte_vid(cb_vid_pa + (i as u64) * GCL_PG));
            i += 1;
        }
        i = 0;
        while i < GCL_CB4_PAGES {
            set_u64(
                t2,
                32 + i,
                gcl_mmu_pte_vid(cb_vid_pa + GCL_CB3_MAX_BYTES + (i as u64) * GCL_PG),
            );
            i += 1;
        }
        i = 0;
        while i < 16 {
            set_u64(
                t2,
                48 + i,
                gcl_mmu_pte_vid(
                    cb_vid_pa + GCL_CB3_MAX_BYTES + GCL_CB4_MAX_BYTES + (i as u64) * GCL_PG,
                ),
            );
            i += 1;
        }
    }
    true
}

/* ===================== C ABI FFI Exports ===================== */

/// Returns hardware QMD `(major << 8) | minor` version for `NV_PMC_BOOT_0`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_qmd_version_for_boot0(boot0: u32) -> u32 {
    qmd_version_for_boot0(boot0)
}

/// Universal QMD v2.02 / v3.00 / v4.00+ builder.
///
/// # Safety
/// `qmd` must point to at least `qmd_words` writable `u32` words; `spec` must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_qmd_build_universal(
    qmd: *mut u32,
    qmd_words: u32,
    spec: *const QmdNodeSpec,
) -> u32 {
    let len = qmd_words as usize;
    if qmd.is_null()
        || !qmd.is_aligned()
        || spec.is_null()
        || !spec.is_aligned()
        || len < 64
        || !slice_byte_bounds_ok::<u32>(len)
    {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(qmd, len) };
    let sp = unsafe { &*spec };
    u32::from(build_qmd_universal(slice, sp))
}

/// Universal in-place QMD slot-0 patcher for v2.02 / v3.00 / v4.00+.
///
/// # Safety
/// `qmd` must point to at least `qmd_words` writable `u32` words; `spec` must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_qmd_patch_fast0_universal(
    qmd: *mut u32,
    qmd_words: u32,
    spec: *const QmdFastPatchSpec,
) -> u32 {
    let len = qmd_words as usize;
    if qmd.is_null()
        || !qmd.is_aligned()
        || spec.is_null()
        || !spec.is_aligned()
        || len < 51
        || !slice_byte_bounds_ok::<u32>(len)
    {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(qmd, len) };
    let sp = unsafe { &*spec };
    u32::from(patch_qmd_fast0_universal(slice, sp))
}

/// Universal in-place CB0 + QMD patcher for `GclHwFastLaunch`.
///
/// # Safety
/// All non-null pointers must be valid for their declared lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_qmd_patch_fast_universal(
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
    let c_len = cb_words as usize;
    let q_len = qmd_words as usize;
    if cb.is_null()
        || !cb.is_aligned()
        || qmd.is_null()
        || !qmd.is_aligned()
        || block.is_null()
        || !block.is_aligned()
        || grid.is_null()
        || !grid.is_aligned()
        || c_len < 18
        || q_len < 27
        || !slice_byte_bounds_ok::<u32>(c_len)
        || !slice_byte_bounds_ok::<u32>(q_len)
    {
        return 0;
    }
    let cb_slice = unsafe { core::slice::from_raw_parts_mut(cb, c_len) };
    let qmd_slice = unsafe { core::slice::from_raw_parts_mut(qmd, q_len) };
    let b = unsafe { core::slice::from_raw_parts(block, 3) };
    let g = unsafe { core::slice::from_raw_parts(grid, 3) };
    let block_arr = [get_u32(b, 0), get_u32(b, 1), get_u32(b, 2)];
    let grid_arr = [get_u32(g, 0), get_u32(g, 1), get_u32(g, 2)];
    u32::from(patch_fast_launch_universal(
        cb_slice,
        qmd_slice,
        block_arr,
        grid_arr,
        va_cb,
        boot0,
        regs_packed,
        cb3_bytes,
        cb4_bytes,
        tag,
    ))
}

/// Scans `items[0..count]` and returns the maximum `lmem_bytes`.
///
/// # Safety
/// `items` must point to at least `count` readable `GclLaunchEx` entries when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_qmd_scan_max_lmem(items: *const GclLaunchEx, count: u32) -> u32 {
    let n = count as usize;
    if items.is_null() || !items.is_aligned() || n == 0 || !slice_byte_bounds_ok::<GclLaunchEx>(n) {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts(items, n) };
    let mut max_lmem = 0u32;
    let mut i = 0usize;
    while i < n {
        if let Some(it) = slice.get(i)
            && it.lmem_bytes > max_lmem
        {
            max_lmem = it.lmem_bytes;
        }
        i += 1;
    }
    max_lmem
}

/// Packs an entire batch of `1..=64` kernel launches into CB0 and QMD ring slots.
///
/// # Safety
/// All non-null pointers must be valid for their declared lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_qmd_pack_batch(
    ctx: *const GclQmdBatchCtx,
    items: *const GclLaunchEx,
    metas: *const GclBatchMeta,
    cb_ring: *mut u32,
    cb_ring_words: u32,
    qmd_ring: *mut u32,
    qmd_ring_words: u32,
) -> u32 {
    if ctx.is_null()
        || !ctx.is_aligned()
        || items.is_null()
        || !items.is_aligned()
        || cb_ring.is_null()
        || !cb_ring.is_aligned()
        || qmd_ring.is_null()
        || !qmd_ring.is_aligned()
    {
        return 0;
    }
    let c = unsafe { &*ctx };
    let n = c.count as usize;
    let cb_len = cb_ring_words as usize;
    let qmd_len = qmd_ring_words as usize;
    if n == 0
        || n > GCL_BATCH_SLOTS
        || !slice_byte_bounds_ok::<GclLaunchEx>(n)
        || !slice_byte_bounds_ok::<u32>(cb_len)
        || !slice_byte_bounds_ok::<u32>(qmd_len)
    {
        return 0;
    }
    let item_slice = unsafe { core::slice::from_raw_parts(items, n) };
    let meta_opt = if c.use_meta != 0 {
        if metas.is_null() || !metas.is_aligned() || !slice_byte_bounds_ok::<GclBatchMeta>(n) {
            return 0;
        }
        Some(unsafe { core::slice::from_raw_parts(metas, n) })
    } else {
        None
    };
    let cb_slice = unsafe { core::slice::from_raw_parts_mut(cb_ring, cb_len) };
    let qmd_slice = unsafe { core::slice::from_raw_parts_mut(qmd_ring, qmd_len) };
    u32::from(pack_batch_launches(
        c, item_slice, meta_opt, cb_slice, qmd_slice,
    ))
}

/// Emits graph-exec pushbuffer words and pushes GPFIFO entries into `ring[0..512]`.
///
/// # Safety
/// `inp`, `gslot` (>=64 u32), `ring` (>=512 u64), and `out_next_put` must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_qmd_emit_graph_exec(
    inp: *const GclGraphExecEmitIn,
    gslot: *mut u32,
    gslot_words: u32,
    ring: *mut u64,
    ring_entries: u32,
    out_next_put: *mut u32,
    out_emitted_state: *mut u32,
) -> u32 {
    let g_len = gslot_words as usize;
    let r_len = ring_entries as usize;
    if inp.is_null()
        || !inp.is_aligned()
        || gslot.is_null()
        || !gslot.is_aligned()
        || ring.is_null()
        || !ring.is_aligned()
        || out_next_put.is_null()
        || !out_next_put.is_aligned()
        || g_len < 64
        || r_len < 512
        || !slice_byte_bounds_ok::<u32>(g_len)
        || !slice_byte_bounds_ok::<u64>(r_len)
    {
        return 0;
    }
    let i_ref = unsafe { &*inp };
    let g_slice = unsafe { core::slice::from_raw_parts_mut(gslot, g_len) };
    let r_slice = unsafe { core::slice::from_raw_parts_mut(ring, r_len) };
    match emit_graph_exec_gpfifo(i_ref, g_slice, r_slice) {
        Some((new_put, emitted_state)) => {
            unsafe {
                out_next_put.write(new_put);
                if !out_emitted_state.is_null() && out_emitted_state.is_aligned() {
                    out_emitted_state.write(u32::from(emitted_state));
                }
            }
            1
        }
        None => 0,
    }
}

/// Plans a 256-byte-aligned CodeArena allocation.
///
/// # Safety
/// `out_plan` must be a valid writable pointer when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_qmd_code_arena_plan(
    text_len: u32,
    c2_len: u32,
    cur_chunk: u32,
    cur_off: u32,
    max_chunks: u32,
    chunk_bytes: u32,
    max_need_bytes: u32,
    vram_backed: u32,
    code_arena_va_base: u64,
    out_plan: *mut GclCodeArenaPlan,
) -> u32 {
    if out_plan.is_null() || !out_plan.is_aligned() {
        return 0;
    }
    match plan_code_arena_alloc(
        text_len,
        c2_len,
        cur_chunk,
        cur_off,
        max_chunks,
        chunk_bytes,
        max_need_bytes,
        vram_backed != 0,
        code_arena_va_base,
    ) {
        Some(plan) => {
            unsafe { out_plan.write(plan) };
            1
        }
        None => 0,
    }
}

/// Zeroes `dst[0..step]` and stages the code + aligned CB2 slice for a CodeArena upload step.
///
/// # Safety
/// `code` must have at least `text_len + c2_len` readable bytes; `dst` must have `step` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_qmd_code_arena_stage_slice(
    code: *const u8,
    text_len: u32,
    c2_len: u32,
    text_aligned: u32,
    copied: u32,
    step: u32,
    dst: *mut u8,
    dst_cap: u32,
) -> u32 {
    let total = (text_len as usize).saturating_add(c2_len as usize);
    let d_len = dst_cap as usize;
    if code.is_null()
        || dst.is_null()
        || step == 0
        || (step as usize) > d_len
        || total > isize::MAX as usize
        || d_len > isize::MAX as usize
    {
        return 0;
    }
    let src_slice = unsafe { core::slice::from_raw_parts(code, total) };
    let dst_slice = unsafe { core::slice::from_raw_parts_mut(dst, d_len) };
    u32::from(stage_code_arena_slice(
        src_slice,
        text_len as usize,
        c2_len as usize,
        text_aligned as usize,
        copied as usize,
        step as usize,
        dst_slice,
    ))
}

/// Populates static control page tables in `GclInstallUserVaspace`.
///
/// # Safety
/// All table pointers must be valid, 8-byte aligned, and at least 512 `u64` entries
/// (`image_u64` at least `5 * 512` `u64` entries).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_qmd_fill_ctrl_pagetables(
    inp: *const GclCtrlPtPaIn,
    image_u64: *mut u64,
    pt0: *mut u64,
    epde0: *mut u64,
    ept0: *mut u64,
    ept1: *mut u64,
    ept2: *mut u64,
) -> u32 {
    if inp.is_null()
        || !inp.is_aligned()
        || image_u64.is_null()
        || !image_u64.is_aligned()
        || pt0.is_null()
        || !pt0.is_aligned()
        || epde0.is_null()
        || !epde0.is_aligned()
        || ept0.is_null()
        || !ept0.is_aligned()
        || ept1.is_null()
        || !ept1.is_aligned()
        || ept2.is_null()
        || !ept2.is_aligned()
    {
        return 0;
    }
    let i_ref = unsafe { &*inp };
    let img = unsafe { core::slice::from_raw_parts_mut(image_u64, 5 * 512) };
    let p0 = unsafe { core::slice::from_raw_parts_mut(pt0, 512) };
    let ep0 = unsafe { core::slice::from_raw_parts_mut(epde0, 512) };
    let et0 = unsafe { core::slice::from_raw_parts_mut(ept0, 512) };
    let et1 = unsafe { core::slice::from_raw_parts_mut(ept1, 512) };
    let et2 = unsafe { core::slice::from_raw_parts_mut(ept2, 512) };
    u32::from(fill_ctrl_pagetables(i_ref, img, p0, ep0, et0, et1, et2))
}

/// Populates VRAM huge-page arena PDE0 leaves, staging PT, and VRAM CB3/CB4/CopyCode PTEs.
///
/// # Safety
/// `epde0` and `spt` must be valid, 8-byte aligned, 512-entry `u64` arrays.
/// `ept2` is optional (may be null) and must be 512-entry `u64` when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_qmd_fill_arena_pagetables(
    epde0: *mut u64,
    spt: *mut u64,
    ept2: *mut u64,
    stage_pt_pa: u64,
    stage_buf_pa: u64,
    code_arena_vid_pa: u64,
    code_max_chunks: u32,
    graph_arena_vid_pa: u64,
    graph_chunks: u32,
    cb_vid_pa: u64,
) -> u32 {
    if epde0.is_null() || !epde0.is_aligned() || spt.is_null() || !spt.is_aligned() {
        return 0;
    }
    let ep0 = unsafe { core::slice::from_raw_parts_mut(epde0, 512) };
    let sp = unsafe { core::slice::from_raw_parts_mut(spt, 512) };
    let t2_opt = if !ept2.is_null() && ept2.is_aligned() {
        Some(unsafe { core::slice::from_raw_parts_mut(ept2, 512) })
    } else {
        None
    };
    u32::from(fill_arena_pagetables(
        ep0,
        sp,
        t2_opt,
        stage_pt_pa,
        stage_buf_pa,
        code_arena_vid_pa,
        code_max_chunks,
        graph_arena_vid_pa,
        graph_chunks,
        cb_vid_pa,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qmd_graph::{build_qmd_node, patch_fast_launch, patch_qmd_fast0};

    const BOOT0_TURING_TU102: u32 = 0x1620_00A1;
    const BOOT0_AMPERE_GA100: u32 = 0x1700_00A1;
    const BOOT0_AMPERE_GA102: u32 = 0x1720_00A1;
    const BOOT0_ADA_AD102: u32 = 0x1920_00A1;
    const BOOT0_HOPPER_GH100: u32 = 0x1800_00A1;
    const BOOT0_BLACKWELL_GB100: u32 = 0x1A00_00A1;
    const BOOT0_BLACKWELL_GB202: u32 = 0x1B20_00A1;

    fn sample_spec(boot0: u32) -> QmdNodeSpec {
        QmdNodeSpec {
            block: [128, 2, 1],
            grid: [64, 4, 2],
            shared_bytes: 16_384,
            regs_packed: 48 | (2 << 8) | (5 << 13),
            lmem_bytes: 512,
            boot0,
            cb0_va: 0x80_4041_0000,
            cb0_size: 0x1160,
            qmd5: 0x38 << 26,
            code_va: 0xBF_8060_0000,
            code_bytes: 4096,
            is_last_batch: 1,
            dep_cnt: 3,
            dep_action: 1,
            next_qmd_va: 0x80_4049_1000,
            sem_va: 0x80_4040_C000,
            sem_val: 0x42,
            sem_release_wfi: 1,
            cb2_va: 0xBF_8040_0000,
            cb2_bytes: 512,
            cb2_inv: 1,
            cb3_va: 0xBF_8041_0000,
            cb3_bytes: 1024,
            cb3_inv: 1,
            cb4_va: 0xBF_8042_0000,
            cb4_bytes: 2048,
            cb4_inv: 1,
            pad: 0,
        }
    }

    #[test]
    fn qmd_version_detection_covers_all_five_generations() {
        assert_eq!(qmd_version_for_boot0(BOOT0_TURING_TU102), QMD_VER_V2_02);
        assert_eq!(qmd_version_for_boot0(BOOT0_AMPERE_GA100), QMD_VER_V3_00);
        assert_eq!(qmd_version_for_boot0(BOOT0_AMPERE_GA102), QMD_VER_V3_00);
        assert_eq!(qmd_version_for_boot0(BOOT0_ADA_AD102), QMD_VER_V3_00);
        assert_eq!(qmd_version_for_boot0(BOOT0_HOPPER_GH100), QMD_VER_V4_00);
        assert_eq!(qmd_version_for_boot0(BOOT0_BLACKWELL_GB100), QMD_VER_V4_00);
        assert_eq!(qmd_version_for_boot0(BOOT0_BLACKWELL_GB202), QMD_VER_V4_01);
        assert_eq!(gcl_rs_qmd_version_for_boot0(BOOT0_TURING_TU102), 0x0202);
        assert_eq!(gcl_rs_qmd_version_for_boot0(BOOT0_HOPPER_GH100), 0x0400);
    }

    #[test]
    fn qmd_v3_universal_is_bit_exact_with_legacy_builder_on_ampere_and_ada() {
        for boot0 in [BOOT0_AMPERE_GA100, BOOT0_AMPERE_GA102, BOOT0_ADA_AD102] {
            let spec = sample_spec(boot0);
            let mut q_legacy = [0xDEAD_BEEFu32; 64];
            let mut q_univ = [0xDEAD_BEEFu32; 64];
            assert!(build_qmd_node(&mut q_legacy, &spec));
            assert!(build_qmd_universal(&mut q_univ, &spec));
            assert_eq!(q_univ, q_legacy, "mismatch for boot0={boot0:#x}");
        }
    }

    #[test]
    fn qmd_v2_turing_layout_encodes_version_packed_grid_and_program_offset() {
        let spec = sample_spec(BOOT0_TURING_TU102);
        let mut q = [0u32; 64];
        assert!(build_qmd_universal(&mut q, &spec));
        // QMD v2.02 header: major=2, minor=2 -> 0x22, bx=128 in hi16
        assert_eq!(q[18], (2 << 4) | 2 | (128 << 16));
        assert_eq!(q[19], 2 | (1 << 16));
        // Grid X in word 12; packed 16-bit Grid Y (lo16) | Grid Z (hi16) in word 13; word 14 = 0
        assert_eq!(q[12], 64);
        assert_eq!(q[13], 4 | (2 << 16));
        assert_eq!(q[14], 0);
        // Word 8 carries 32-bit PROGRAM_OFFSET; word 51 carries SM75 SASS version (0x75)
        assert_eq!(q[8], spec.code_va as u32);
        assert_eq!(q[51] >> 24, 0x75);
        assert_eq!(q[52], 0);
    }

    #[test]
    fn qmd_v4_hopper_and_blackwell_encode_version_sass_and_cluster_dims() {
        for (boot0, expected_minor, expected_sass) in [
            (BOOT0_HOPPER_GH100, 0u32, 0x90u32),
            (BOOT0_BLACKWELL_GB100, 0u32, 0xA0u32),
            (BOOT0_BLACKWELL_GB202, 1u32, 0xC0u32),
        ] {
            let spec = sample_spec(boot0);
            let mut q = [0u32; 64];
            assert!(build_qmd_universal(&mut q, &spec));
            assert_eq!(q[18], (4 << 4) | expected_minor | (128 << 16));
            assert_eq!(q[12], 64);
            assert_eq!(q[13], 4);
            assert_eq!(q[14], 2);
            assert_eq!(q[51] >> 24, expected_sass);
            assert_eq!(q[52], 1 | (1 << 8) | (1 << 16));
            // Prefetch populated on v4 just like v3
            assert_eq!(q[8], (spec.code_va >> 8) as u32);
        }
    }

    #[test]
    fn qmd_fast_patch_v3_bit_exact_and_v2_v4_correct() {
        let fp_amp = QmdFastPatchSpec {
            block: [256, 1, 1],
            grid: [12, 3, 2],
            shared_bytes: 8192,
            regs_packed: 32 | (1 << 8),
            lmem_bytes: 0,
            boot0: BOOT0_AMPERE_GA102,
            qmd5: 0x08 << 26,
            tag: 99,
            cb3_va: 0xBF_8041_0000,
            cb3_bytes: 256,
            cb4_bytes: 512,
            cb4_va: 0xBF_8042_0000,
        };
        let mut q_leg = [0u32; 64];
        let mut q_uni = [0u32; 64];
        assert!(patch_qmd_fast0(&mut q_leg, &fp_amp));
        assert!(patch_qmd_fast0_universal(&mut q_uni, &fp_amp));
        assert_eq!(q_uni, q_leg);

        // Fast launch v3 bit-exact
        let mut cb_l = [0u32; 20];
        let mut cb_u = [0u32; 20];
        let mut q_fl_l = [0u32; 64];
        let mut q_fl_u = [0u32; 64];
        assert!(patch_fast_launch(
            &mut cb_l,
            &mut q_fl_l,
            [64, 2, 1],
            [8, 4, 2],
            0x80_4041_0000,
            BOOT0_ADA_AD102,
            40,
            256,
            0,
            7,
        ));
        assert!(patch_fast_launch_universal(
            &mut cb_u,
            &mut q_fl_u,
            [64, 2, 1],
            [8, 4, 2],
            0x80_4041_0000,
            BOOT0_ADA_AD102,
            40,
            256,
            0,
            7,
        ));
        assert_eq!(cb_u, cb_l);
        assert_eq!(q_fl_u, q_fl_l);

        // Turing v2 fast patch packs grid Y/Z in word 13
        let mut fp_tur = fp_amp;
        fp_tur.boot0 = BOOT0_TURING_TU102;
        let mut q_tur = [0u32; 64];
        assert!(patch_qmd_fast0_universal(&mut q_tur, &fp_tur));
        assert_eq!(q_tur[18], 0x22 | (256 << 16));
        assert_eq!(q_tur[13], 3 | (2 << 16));
        assert_eq!(q_tur[14], 0);
    }

    #[test]
    fn code_arena_plan_and_stage_slice_vram_and_sysmem() {
        let va_base = 0xBF_8060_0000u64;
        let plan = plan_code_arena_alloc(
            300,
            100,
            0,
            0,
            64,
            2 * 1024 * 1024,
            4 * 1024 * 1024 + 65_536,
            true,
            va_base,
        )
        .expect("vram plan");
        assert_eq!(plan.text_aligned, 512);
        assert_eq!(plan.c2_aligned, 256);
        assert_eq!(plan.need, 768);
        assert_eq!(plan.out_code_va, va_base);
        assert_eq!(plan.out_cb2_va, va_base + 512);
        assert_eq!(plan.next_chunk, 0);
        assert_eq!(plan.next_off, 768);

        let mut src = vec![0u8; 400];
        for (i, b) in src.iter_mut().enumerate() {
            *b = (i & 0xFF) as u8;
        }
        let mut stage = vec![0xAAu8; 768];
        assert!(stage_code_arena_slice(
            &src, 300, 100, 512, 0, 768, &mut stage
        ));
        assert_eq!(&stage[..300], &src[..300]);
        assert!(stage[300..512].iter().all(|&b| b == 0));
        assert_eq!(&stage[512..612], &src[300..400]);
        assert!(stage[612..768].iter().all(|&b| b == 0));

        // SysMem rollover to next chunk when remaining space is insufficient
        let sys_plan = plan_code_arena_alloc(
            256,
            0,
            0,
            2 * 1024 * 1024 - 128,
            4,
            2 * 1024 * 1024,
            2 * 1024 * 1024,
            false,
            va_base,
        )
        .expect("sysmem rollover");
        assert_eq!(sys_plan.alloc_chunk, 1);
        assert_eq!(sys_plan.alloc_off, 0);
        assert_eq!(sys_plan.out_code_va, va_base + 0x20_0000);
    }

    #[test]
    fn graph_exec_gpfifo_linear_and_dag() {
        let mut gslot = [0u32; 64];
        let mut ring = [0u64; 512];
        let lin_in = GclGraphExecEmitIn {
            va_slot: 0x80_404E_0000,
            va_sem: 0x80_4040_C000,
            va_ce2_sem: 0x80_4040_C380,
            start_qmd_va: 0xBF_8880_0400,
            push_va: 0,
            lmem_va: 0x80_8000_0000,
            lmem_per_tpc: 0x40_0000,
            tsc_va: 0xBF_8044_8000,
            tic_va: 0xBF_8044_0000,
            is_dag: 0,
            use_vram_push: 0,
            need_prev_wait: 1,
            prev_tag: 10,
            tag: 11,
            need_ce2_acq: 1,
            ce2_tag: 5,
            need_state: 1,
            compute_class: 0xC7C0,
            has_tex_pool: 1,
            push_words: 0,
            cur_put: 3,
            lmem_max_sm_count: 0,
        };
        let (put1, emitted) = emit_graph_exec_gpfifo(&lin_in, &mut gslot, &mut ring).unwrap();
        assert_eq!(put1, 4);
        assert!(emitted);
        assert_ne!(ring[3], 0);

        let mut dag_in = lin_in;
        dag_in.is_dag = 1;
        dag_in.use_vram_push = 1;
        dag_in.push_va = 0xBF_8880_4000;
        dag_in.push_words = 64;
        dag_in.cur_put = put1;
        let (put2, emitted2) = emit_graph_exec_gpfifo(&dag_in, &mut gslot, &mut ring).unwrap();
        // prev_wait + ce2_acq + state + dag_pb + sem_rel = 5 GPFIFO entries
        assert_eq!(put2, put1 + 5);
        assert!(emitted2);
    }

    #[test]
    fn ctrl_and_arena_pagetables_populate_valid_entries() {
        let inp = GclCtrlPtPaIn {
            image_pa: 0x1000_0000,
            gr_pa: 0x2000_0000,
            ce2_ring_pa: 0x3000_0000,
            nvdec_ring_pa: 0x3001_0000,
            nvenc_ring_pa: 0x3002_0000,
            user_pt0_pa: 0x4000_0000,
            sem_pa: 0x5000_0000,
            cb_pa: 0x5010_0000,
            qmd_pa: 0x5020_0000,
            push_pa: 0x5030_0000,
            ctrl_ext_pde0_pa: 0x6000_0000,
            ctrl_ext_pt0_pa: 0x6001_0000,
            ctrl_ext_pt1_pa: 0x6002_0000,
            ctrl_ext_pt2_pa: 0x6003_0000,
            code_pa: 0x7000_0000,
            cb2_pa: 0x7040_0000,
            cb3_pa: 0x7041_0000,
            cb4_pa: 0x7042_0000,
            tex_pool_pa: 0x7043_0000,
        };
        let mut img = vec![0u64; 5 * 512];
        let mut pt0 = vec![0u64; 512];
        let mut epde0 = vec![0u64; 512];
        let mut ept0 = vec![0u64; 512];
        let mut ept1 = vec![0u64; 512];
        let mut ept2 = vec![0u64; 512];
        assert!(fill_ctrl_pagetables(
            &inp, &mut img, &mut pt0, &mut epde0, &mut ept0, &mut ept1, &mut ept2
        ));
        assert_eq!(pt0[12], gcl_mmu_pte_sys(inp.sem_pa));
        assert_eq!(pt0[144], gcl_mmu_pte_sys(inp.qmd_pa));
        assert_eq!(pt0[208 + 63], gcl_mmu_pte_sys(inp.push_pa + 63 * GCL_PG));
        assert_eq!(img[2048 + 2], gcl_mmu_pte_sys(inp.ce2_ring_pa));
        assert_eq!(ept2[64 + 15], gcl_mmu_pte_sys(inp.tex_pool_pa + 15 * GCL_PG));

        let mut spt = vec![0u64; 512];
        assert!(fill_arena_pagetables(
            &mut epde0,
            &mut spt,
            Some(&mut ept2),
            0x6004_0000,
            0x7100_0000,
            0x1_0000_0000,
            16,
            0x2_0000_0000,
            24,
            0x3_0000_0000,
        ));
        assert_eq!(epde0[GCL_CODE_ARENA_PDE0_BASE * 2], gcl_mmu_pte_vid(0x1_0000_0000));
        assert_eq!(epde0[GCL_GRAPH_ARENA_PDE0_BASE * 2], gcl_mmu_pte_vid(0x2_0000_0000));
        assert_eq!(ept2[16], gcl_mmu_pte_vid(0x3_0000_0000));
    }

    #[test]
    fn pack_batch_launches_chains_multi_slot_and_fast_patches_slot0() {
        let mut items = vec![
            GclLaunchEx {
                magic: 0,
                grid: [8, 2, 1],
                block: [128, 1, 1],
                shared_bytes: 4096,
                regs: 32 | (1 << 8),
                lmem_bytes: 0,
                prog_id: 1,
                buf_count: 0,
                param_bytes: 8,
                buf_ids: [0; 8],
                buf_offs: [0; 8],
                params: [0u8; 4096],
                rep: [0; 4],
            };
            2
        ];
        items[0].params[0..4].copy_from_slice(&0x1122_3344u32.to_le_bytes());
        items[1].params[0..4].copy_from_slice(&0x5566_7788u32.to_le_bytes());
        let metas = [
            GclBatchMeta {
                code_va: 0xBF_8060_0000,
                code_bytes: 1024,
                ..Default::default()
            },
            GclBatchMeta {
                code_va: 0xBF_8060_1000,
                code_bytes: 2048,
                ..Default::default()
            },
        ];
        let mut cb_ring = vec![0u32; GCL_BATCH_SLOTS * GCL_CB_SLOT_WORDS];
        let mut qmd_ring = vec![0u32; GCL_BATCH_SLOTS * GCL_QMD_SLOT_WORDS];
        let ctx = GclQmdBatchCtx {
            ctrl_va_base: 0x80_4040_0000,
            code_ext_va: 0xBF_8000_0000,
            cb2_ext_va: 0xBF_8040_0000,
            cb3_ext_va: 0xBF_8041_0000,
            cb4_ext_va: 0xBF_8042_0000,
            last_code_va: 0,
            boot0: BOOT0_HOPPER_GH100,
            count: 2,
            slot_base: 0,
            bank: 0,
            use_meta: 1,
            code_changed: 0,
            data_dirty: 1,
            qmd0_init: 0,
            tag: 77,
            pending_code_bytes: 0,
            pending_cb2_bytes: 0,
            last_cb2_bytes: 0,
            cb3_bytes: 0,
            cb4_bytes: 0,
            has_pending_cb2: 0,
            _pad: 0,
        };
        assert!(pack_batch_launches(
            &ctx,
            &items,
            Some(&metas),
            &mut cb_ring,
            &mut qmd_ring
        ));
        // Slot 0 params written at CB0 + 0x160 (word 88)
        assert_eq!(cb_ring[0x160 / 4], 0x1122_3344);
        assert_eq!(cb_ring[GCL_CB_SLOT_WORDS + 0x160 / 4], 0x5566_7788);
        // Slot 0 chains to slot 1 QMD VA; slot 1 releases sem_val = 77
        let q0 = &qmd_ring[0..64];
        let q1 = &qmd_ring[GCL_QMD_SLOT_WORDS..GCL_QMD_SLOT_WORDS + 64];
        assert_eq!(q0[18], (4 << 4) | (128 << 16));
        assert_eq!(q0[15], ((0x80_4040_0000u64 + 145 * GCL_PG) >> 8) as u32);
        assert_ne!(q0[16], 0);
        assert_eq!(q1[16], 0);
        assert_eq!(q1[26], 77);
    }

    #[test]
    fn ffi_null_and_bounds_guards_are_panic_free() {
        unsafe {
            assert_eq!(
                gcl_rs_qmd_build_universal(core::ptr::null_mut(), 64, core::ptr::null()),
                0
            );
            assert_eq!(
                gcl_rs_qmd_patch_fast0_universal(core::ptr::null_mut(), 64, core::ptr::null()),
                0
            );
            assert_eq!(
                gcl_rs_qmd_scan_max_lmem(core::ptr::null(), 4),
                0
            );
            assert_eq!(
                gcl_rs_qmd_pack_batch(
                    core::ptr::null(),
                    core::ptr::null(),
                    core::ptr::null(),
                    core::ptr::null_mut(),
                    0,
                    core::ptr::null_mut(),
                    0
                ),
                0
            );
            assert_eq!(
                gcl_rs_qmd_code_arena_plan(
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    core::ptr::null_mut()
                ),
                0
            );
        }
    }
}
