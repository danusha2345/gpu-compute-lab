//! Panic-free `#![no_std]` CE2 DMA copy descriptor builders & MMU/BAR1 page-entry helpers
//! for `gcl_kmdf.sys` and `gcl_wddm.sys`.
//!
//! Universal across NVIDIA Turing (`0x160..=0x16f`), Ampere (`0x170..=0x17f`),
//! Hopper (`0x180..=0x18f`), Ada (`0x190..=0x19f`), and Blackwell (`0x1a0..=0x1af`).
//! Zero panicking indexing, unchecked division, or `unwrap()` (`PANIC_SYMS=0`).

use crate::bar1_window::{GclBar1RebindSeq, gcl_bar1_rebind_seq};
use crate::ce_pushbuf::{gcl_hw_emit_ce_copy2d, gcl_hw_emit_ce_linear};
use crate::hw_packets::gcl_rs_pkt_pramin_window;
use crate::mmu_pte::{
    gcl_bar1_inv_cmd, gcl_bar1_is_ampere, gcl_hw_copy_class_for_boot0, gcl_mmu_pte_sys,
    gcl_mmu_pte_sys_cached, gcl_mmu_pte_vid,
};

pub const GCL_RS_MMU_MODE_CLEAR: u32 = 0;
pub const GCL_RS_MMU_MODE_VID: u32 = 1;
pub const GCL_RS_MMU_MODE_SYS: u32 = 2;
pub const GCL_RS_MMU_MODE_SYS_CACHED: u32 = 3;
pub const GCL_RS_MMU_MODE_PFN_SYS: u32 = 4;

pub const GCL_RS_VA_INVALID: u32 = 0;
pub const GCL_RS_VA_SMALL_USER: u32 = 1;
pub const GCL_RS_VA_BIG_PDE1: u32 = 2;

const GCL_PG: u64 = 4096;
const GCL_PG_MASK: u64 = GCL_PG - 1;
const GCL_HUGE_2M_MASK: u64 = 0x1f_ffff;
const GCL_CTRL_VA_BASE: u64 = 0x80_4040_0000;
const GCL_APERTURE: u32 = 0x0070_0000;
const GCL_CE2_SEM_OFF: u64 = 0x380;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GclRsTlbInvPlan {
    pub inv_pdb: u32,
    pub inv_upper: u32,
    pub inv_cmd: u32,
    pub write_pdb: u32,
    pub ampere_rebind: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GclRsVaRangePlan {
    pub kind: u32,
    pub page_count: u32,
    pub start_page: u64,
    pub first_pt: u64,
    pub last_pt: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GclRsCeChannelIn {
    pub hw_ready: u32,
    pub ce_ready: u32,
    pub ce_disabled: u32,
    pub ce2_ready: u32,
    pub ce2_disabled: u32,
    pub ce2_ring_ready: u32,
    pub ce2_doorbell: u32,
    pub boot0: u32,
    pub copy_class: u32,
    pub ce2_runlist: u32,
    pub gr_runlist: u32,
    pub async_mode: u32,
    pub ring_slot: u32,
    pub pad0: u32,
    pub ce2_userd_pa: u64,
    pub gr_userd_pa: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GclRsCeChannelOut {
    pub use_ce2: u32,
    pub sel_userd: u32,
    pub off_userd: u32,
    pub runlist: u32,
    pub doorbell_val: u32,
    pub needs_db_probe: u32,
    pub copy_class: u32,
    pub push_off: u32,
    pub sem_off: u64,
    pub va_sem: u64,
    pub pa_userd: u64,
    pub va_push: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GclRsCeVramChunkPlan {
    pub xfer_bytes: u64,
    pub n_pages: u32,
    pub next_cursor: u32,
    pub base_slot: u64,
    pub next_half_idx: u64,
    pub src_va: u64,
    pub dst_va: u64,
}

#[inline]
fn make_pte_for_mode(pa: u64, mode: u32) -> u64 {
    match mode {
        GCL_RS_MMU_MODE_VID => gcl_mmu_pte_vid(pa),
        GCL_RS_MMU_MODE_SYS | GCL_RS_MMU_MODE_PFN_SYS => gcl_mmu_pte_sys(pa),
        GCL_RS_MMU_MODE_SYS_CACHED => gcl_mmu_pte_sys_cached(pa),
        _ => 0,
    }
}

#[inline]
fn is_ampere_ga10x(boot0: u32) -> bool {
    let chip = (boot0 >> 20) & 0x1ff;
    (0x172..=0x17f).contains(&chip)
}

#[inline]
fn resolve_copy_class(boot0: u32, copy_class: u32) -> u32 {
    if copy_class != 0 {
        copy_class
    } else {
        gcl_hw_copy_class_for_boot0(boot0)
    }
}

/// Compute universal Turing..Blackwell `VF_MMU_INVALIDATE` register sequence for either
/// the user VASpace PDB (`is_bar1 == 0`) or BAR1 root (`is_bar1 != 0`).
///
/// # Safety
/// `out` must be a valid aligned writable pointer to `GclRsTlbInvPlan`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ce_mmu_tlb_inv_plan(
    pdb_pa: u64,
    boot0: u32,
    is_bar1: u32,
    blk_reg: u32,
    vram_bytes: u64,
    out: *mut GclRsTlbInvPlan,
) -> u32 {
    if out.is_null() || !out.is_aligned() || pdb_pa == 0 || (pdb_pa & GCL_PG_MASK) != 0 {
        return 0;
    }
    let plan = if is_bar1 == 0 {
        let number = pdb_pa >> 12;
        GclRsTlbInvPlan {
            inv_pdb: (((number & 0x0fff_ffff) << 4) | 2) as u32,
            inv_upper: (number >> 28) as u32,
            inv_cmd: 0x8000_0001,
            write_pdb: 1,
            ampere_rebind: 0,
        }
    } else {
        let mut seq: GclBar1RebindSeq = unsafe { core::mem::zeroed() };
        let ok = unsafe { gcl_bar1_rebind_seq(boot0, blk_reg, vram_bytes, pdb_pa, &mut seq) };
        if ok != 0 {
            GclRsTlbInvPlan {
                inv_pdb: seq.inv_pdb,
                inv_upper: seq.inv_upper,
                inv_cmd: seq.inv_cmd,
                write_pdb: seq.write_pdb_regs,
                ampere_rebind: seq.needs_ampere_rebind,
            }
        } else {
            let inv_cmd = gcl_bar1_inv_cmd(boot0);
            GclRsTlbInvPlan {
                inv_pdb: (((pdb_pa >> 12) & 0x0fff_ffff) << 4) as u32,
                inv_upper: ((pdb_pa >> 40) & 0x000f_ffff) as u32,
                inv_cmd,
                write_pdb: u32::from(inv_cmd != 0x8000_0003),
                ampere_rebind: gcl_bar1_is_ampere(boot0),
            }
        }
    };
    unsafe {
        out.write(plan);
    }
    1
}

/// Validate and classify a GPU VA range into small `UserPts` (`1`), big multi-PDE1 (`2`),
/// or invalid (`0`), returning page counts and PT bounds without overflow.
///
/// # Safety
/// `out` must be a valid aligned writable pointer to `GclRsVaRangePlan`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ce_mmu_classify_va_range(
    gpu_va: u64,
    size_bytes: u64,
    require_aligned: u32,
    user_base: u64,
    max_user_pts: u32,
    big_base: u64,
    big_max_pages: u64,
    out: *mut GclRsVaRangePlan,
) -> u32 {
    if out.is_null() || !out.is_aligned() || gpu_va == 0 || size_bytes == 0 {
        return GCL_RS_VA_INVALID;
    }
    if require_aligned != 0 && (gpu_va & GCL_PG_MASK) != 0 {
        return GCL_RS_VA_INVALID;
    }
    let Some(size_m1) = size_bytes.checked_sub(1) else {
        return GCL_RS_VA_INVALID;
    };
    let page_count = (size_m1 >> 12).saturating_add(1);
    if page_count == 0 || page_count > big_max_pages || page_count > u32::MAX as u64 {
        return GCL_RS_VA_INVALID;
    }
    let Some(span_bytes) = page_count.checked_mul(GCL_PG) else {
        return GCL_RS_VA_INVALID;
    };
    let Some(end_va) = gpu_va.checked_add(span_bytes) else {
        return GCL_RS_VA_INVALID;
    };

    let user_limit = user_base.saturating_add((max_user_pts as u64).saturating_mul(512 * GCL_PG));
    if gpu_va >= user_base && end_va <= user_limit {
        let start_page = (gpu_va - user_base) >> 12;
        let last_page = start_page.saturating_add(page_count - 1);
        unsafe {
            out.write(GclRsVaRangePlan {
                kind: GCL_RS_VA_SMALL_USER,
                page_count: page_count as u32,
                start_page,
                first_pt: start_page >> 9,
                last_pt: last_page >> 9,
            });
        }
        return GCL_RS_VA_SMALL_USER;
    }

    let big_limit = big_base.saturating_add(big_max_pages.saturating_mul(GCL_PG));
    if gpu_va >= big_base && end_va <= big_limit {
        let start_page = (gpu_va - big_base) >> 12;
        let last_page = start_page.saturating_add(page_count - 1);
        unsafe {
            out.write(GclRsVaRangePlan {
                kind: GCL_RS_VA_BIG_PDE1,
                page_count: page_count as u32,
                start_page,
                first_pt: start_page >> 9,
                last_pt: last_page >> 9,
            });
        }
        return GCL_RS_VA_BIG_PDE1;
    }

    GCL_RS_VA_INVALID
}

/// Return 1 if PT slot `pt_abs` is completely covered by `[start_page, end_page)` and its
/// corresponding physical address is 2 MiB aligned for a PDE0 huge-page leaf.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ce_mmu_big_slot_is_full_2m(
    pt_abs: u64,
    start_page: u64,
    end_page: u64,
    base_pa: u64,
) -> u32 {
    let pt_start = pt_abs << 9;
    let pt_end = pt_start.saturating_add(512);
    if pt_start < start_page || pt_end > end_page {
        return 0;
    }
    let pa = base_pa.wrapping_add((pt_start - start_page) << 12);
    u32::from((pa & GCL_HUGE_2M_MASK) == 0)
}

/// Fill or clear a contiguous range of 4 KiB PTEs inside `Hw->UserPts[]`.
/// Reads `Cpu` pointers directly via `dma_stride` and `cpu_off` (no C temp arrays).
///
/// # Safety
/// `user_pts_base` must point to an array of `max_user_pts` descriptors of byte stride
/// `dma_stride` where offset `cpu_off` holds a `*mut u64` (or null) page-table pointer.
/// If `pas_or_pfns` is non-null, it must contain at least `page_count` `u64` entries.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ce_mmu_fill_user_pts(
    user_pts_base: *const u8,
    dma_stride: u32,
    cpu_off: u32,
    max_user_pts: u32,
    start_page: u32,
    page_count: u32,
    pas_or_pfns: *const u64,
    base_pa: u64,
    mode: u32,
) -> u32 {
    if user_pts_base.is_null() || dma_stride == 0 || (cpu_off as usize) + 8 > (dma_stride as usize) {
        return 0;
    }
    let mut i = 0u32;
    while i < page_count {
        let Some(slot) = start_page.checked_add(i) else {
            return 0;
        };
        let pt_idx = slot >> 9;
        let pte_idx = (slot & 511) as usize;
        if pt_idx >= max_user_pts {
            if mode == GCL_RS_MMU_MODE_CLEAR {
                break;
            }
            return 0;
        }
        let desc_off = (pt_idx as usize).saturating_mul(dma_stride as usize);
        let pt_cpu = unsafe {
            let ptr_loc = user_pts_base.add(desc_off).add(cpu_off as usize) as *const *mut u64;
            ptr_loc.read_unaligned()
        };
        if pt_cpu.is_null() {
            if mode == GCL_RS_MMU_MODE_CLEAR {
                i += 1;
                continue;
            }
            return 0;
        }
        let pte = if mode == GCL_RS_MMU_MODE_CLEAR {
            0u64
        } else if !pas_or_pfns.is_null() {
            let raw = unsafe { pas_or_pfns.add(i as usize).read() };
            let pa = if mode == GCL_RS_MMU_MODE_PFN_SYS {
                raw << 12
            } else {
                raw
            };
            make_pte_for_mode(pa, mode)
        } else {
            let pa = base_pa.wrapping_add((i as u64) << 12);
            make_pte_for_mode(pa, mode)
        };
        unsafe {
            pt_cpu.add(pte_idx).write(pte);
        }
        i += 1;
    }
    1
}

/// Fill or clear a contiguous range in the multi-PDE1 BigVa pool, automatically emitting
/// 2 MiB PDE0 huge-page leaves when aligned and no 4 KiB PT is attached, or 4 KiB PTEs
/// otherwise.
///
/// # Safety
/// `big_pde0_base` must point to `pde1_count` descriptors of stride `dma_stride`, and
/// `big_pts_arr` must point to `pde1_count` pointers each pointing to 256 descriptors (or null).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ce_mmu_fill_big_range(
    big_pde0_base: *const u8,
    big_pts_arr: *const *const u8,
    dma_stride: u32,
    cpu_off: u32,
    pde1_count: u32,
    start_page: u64,
    page_count: u32,
    base_pa: u64,
    mode: u32,
) -> u32 {
    if big_pde0_base.is_null()
        || big_pts_arr.is_null()
        || dma_stride == 0
        || (cpu_off as usize) + 8 > (dma_stride as usize)
    {
        return 0;
    }
    let stride = dma_stride as usize;
    let c_off = cpu_off as usize;
    let mut i = 0u32;
    while i < page_count {
        let slot = start_page.wrapping_add(i as u64);
        let pt_abs = slot >> 9;
        let p1 = (pt_abs >> 8) as u32;
        let p0 = (pt_abs & 255) as usize;
        let slot_idx = (slot & 511) as u32;
        let rem = page_count - i;
        if p1 >= pde1_count {
            break;
        }
        let pde0_cpu = unsafe {
            let loc = big_pde0_base
                .add((p1 as usize).saturating_mul(stride))
                .add(c_off) as *const *mut u64;
            loc.read_unaligned()
        };
        let pts_p1 = unsafe { big_pts_arr.add(p1 as usize).read() };
        let pt0_cpu = if !pts_p1.is_null() {
            unsafe {
                let loc = pts_p1.add(p0.saturating_mul(stride)).add(c_off) as *const *mut u64;
                loc.read_unaligned()
            }
        } else {
            core::ptr::null_mut()
        };

        if mode == GCL_RS_MMU_MODE_CLEAR {
            if !pde0_cpu.is_null() && slot_idx == 0 && rem >= 512 {
                let leaf = unsafe { pde0_cpu.add(p0 * 2).read() };
                if (leaf & 1) != 0 || pt0_cpu.is_null() {
                    unsafe {
                        pde0_cpu.add(p0 * 2).write(0);
                        pde0_cpu.add(p0 * 2 + 1).write(0);
                    }
                    i += 512;
                    continue;
                }
            }
            let chunk = (512 - slot_idx).min(rem);
            if !pt0_cpu.is_null() {
                let mut k = 0u32;
                while k < chunk {
                    unsafe {
                        pt0_cpu.add((slot_idx + k) as usize).write(0);
                    }
                    k += 1;
                }
            }
            i += chunk;
        } else {
            let pa = base_pa.wrapping_add((i as u64) << 12);
            if !pde0_cpu.is_null()
                && slot_idx == 0
                && rem >= 512
                && (pa & GCL_HUGE_2M_MASK) == 0
                && pt0_cpu.is_null()
            {
                unsafe {
                    pde0_cpu.add(p0 * 2).write(make_pte_for_mode(pa, mode));
                    pde0_cpu.add(p0 * 2 + 1).write(0);
                }
                i += 512;
            } else {
                let chunk = (512 - slot_idx).min(rem);
                if !pt0_cpu.is_null() {
                    let mut k = 0u32;
                    while k < chunk {
                        let pte = make_pte_for_mode(pa.wrapping_add((k as u64) << 12), mode);
                        unsafe {
                            pt0_cpu.add((slot_idx + k) as usize).write(pte);
                        }
                        k += 1;
                    }
                }
                i += chunk;
            }
        }
    }
    1
}

/// Select CE2 async channel vs GRCE fallback channel and populate all PRAMIN, semaphore,
/// doorbell, copy-class, and pushbuffer slot descriptors in one shot.
///
/// # Safety
/// `inp` and `out` must be valid aligned pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ce_select_channel(
    inp: *const GclRsCeChannelIn,
    out: *mut GclRsCeChannelOut,
) -> u32 {
    if inp.is_null() || !inp.is_aligned() || out.is_null() || !out.is_aligned() {
        return 0;
    }
    let cfg = unsafe { inp.read() };
    let use_ce2 = cfg.ce2_ready != 0
        && cfg.ce2_disabled == 0
        && cfg.ce2_ring_ready != 0
        && cfg.ce2_userd_pa != 0;
    if cfg.hw_ready == 0 || (!use_ce2 && (cfg.ce_ready == 0 || cfg.ce_disabled != 0)) {
        return 0;
    }
    let sem_off = if use_ce2 { GCL_CE2_SEM_OFF } else { 0 };
    let va_sem = GCL_CTRL_VA_BASE + 12 * GCL_PG + sem_off;
    let pa_userd = if use_ce2 {
        cfg.ce2_userd_pa
    } else {
        cfg.gr_userd_pa
    };
    let mut sel_userd = 0u32;
    let mut off_userd = 0u32;
    unsafe {
        gcl_rs_pkt_pramin_window(pa_userd, GCL_APERTURE, &mut sel_userd, &mut off_userd);
    }
    let runlist = if use_ce2 {
        cfg.ce2_runlist
    } else {
        cfg.gr_runlist
    };
    let needs_db_probe = u32::from(use_ce2 && (cfg.ce2_doorbell & 0x8000_0000) == 0);
    let doorbell_val = if use_ce2 {
        cfg.ce2_doorbell & 0x7fff_ffff
    } else {
        runlist << 16
    };
    let (push_off, va_push) = if cfg.async_mode != 0 {
        let slot = cfg.ring_slot & 255;
        (
            2 * (GCL_PG as u32) + slot * 256,
            GCL_CTRL_VA_BASE + 210 * GCL_PG + (slot as u64) * 256,
        )
    } else {
        (18 * (GCL_PG as u32), GCL_CTRL_VA_BASE + 226 * GCL_PG)
    };
    unsafe {
        out.write(GclRsCeChannelOut {
            use_ce2: u32::from(use_ce2),
            sel_userd,
            off_userd,
            runlist,
            doorbell_val,
            needs_db_probe,
            copy_class: resolve_copy_class(cfg.boot0, cfg.copy_class),
            push_off,
            sem_off,
            va_sem,
            pa_userd,
            va_push,
        });
    }
    1
}

/// Build a complete CE linear DMA pushbuffer descriptor: optional GR0 semaphore acquire,
/// universal Turing..Blackwell copy class `SET_OBJECT`, `<= 64 MiB` linear `LAUNCH_DMA`
/// chunks, semaphore release, and optional GR WFI.
///
/// # Safety
/// `push` must point to at least `cap` writable `u32` words; `out_next_done` must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ce_build_linear_desc(
    push: *mut u32,
    cap: u32,
    boot0: u32,
    copy_class: u32,
    src_va: u64,
    dst_va: u64,
    total_bytes: u64,
    start_done: u64,
    max_words: u32,
    va_sem: u64,
    tag: u32,
    emit_gr_wfi: u32,
    need_gr_acq: u32,
    va_gr_sem: u64,
    gr_tag: u32,
    out_next_done: *mut u64,
) -> u32 {
    if push.is_null() || cap == 0 || out_next_done.is_null() {
        return 0;
    }
    let acq_words = if need_gr_acq != 0 && cap >= 6 {
        unsafe {
            push.add(0).write((1u32 << 29) | (5u32 << 16) | (0x5cu32 >> 2));
            push.add(1).write(va_gr_sem as u32);
            push.add(2).write(((va_gr_sem >> 32) as u32) & 0xff);
            push.add(3).write(gr_tag);
            push.add(4).write(0);
            push.add(5).write(0x0000_1003);
        }
        6u32
    } else {
        0
    };
    let rem_cap = cap.saturating_sub(acq_words);
    let rem_max = max_words.saturating_sub(acq_words);
    let cls = resolve_copy_class(boot0, copy_class);
    let body_words = unsafe {
        gcl_hw_emit_ce_linear(
            push.add(acq_words as usize),
            rem_cap as usize,
            cls,
            src_va,
            dst_va,
            total_bytes,
            start_done,
            rem_max,
            va_sem,
            tag,
            emit_gr_wfi,
            out_next_done,
        )
    };
    acq_words.saturating_add(body_words)
}

/// Validate a 2D pitched CE copy descriptor. Returns 1 if valid, 0 otherwise.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ce_validate_copy2d(
    src_va: u64,
    dst_va: u64,
    src_pitch: u32,
    dst_pitch: u32,
    width: u32,
    height: u32,
) -> u32 {
    if src_va == 0
        || dst_va == 0
        || width == 0
        || height == 0
        || src_pitch > 0x7fff_ffff
        || dst_pitch > 0x7fff_ffff
        || width > src_pitch
        || width > dst_pitch
    {
        return 0;
    }
    1
}

/// Build a universal Turing..Blackwell 2D pitched CE copy pushbuffer descriptor.
///
/// # Safety
/// `push` must point to at least `cap` writable `u32` words.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ce_build_copy2d_desc(
    push: *mut u32,
    cap: u32,
    boot0: u32,
    copy_class: u32,
    src_va: u64,
    dst_va: u64,
    src_pitch: u32,
    dst_pitch: u32,
    width: u32,
    height: u32,
    va_sem: u64,
    tag: u32,
) -> u32 {
    if push.is_null()
        || cap == 0
        || gcl_rs_ce_validate_copy2d(src_va, dst_va, src_pitch, dst_pitch, width, height) == 0
    {
        return 0;
    }
    let cls = resolve_copy_class(boot0, copy_class);
    unsafe {
        gcl_hw_emit_ce_copy2d(
            push,
            cap as usize,
            cls,
            src_va,
            dst_va,
            src_pitch,
            dst_pitch,
            width,
            height,
            va_sem,
            tag,
        )
    }
}

/// Plan one chunk of the double-buffered VRAM staging copy loop (`GclHwCopyVram`).
///
/// # Safety
/// `out` must be a valid aligned writable pointer to `GclRsCeVramChunkPlan`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ce_plan_vram_copy_chunk(
    total_bytes: u64,
    done: u64,
    use_ce_pipe: u32,
    use_ce: u32,
    max_chunk: u64,
    half_pages: u64,
    total_pages: u32,
    cur_cursor: u32,
    half_idx: u64,
    staging_va_base: u64,
    gpu_va: u64,
    gpu_off: u64,
    page_off: u32,
    is_write: u32,
    out: *mut GclRsCeVramChunkPlan,
) -> u32 {
    if out.is_null() || !out.is_aligned() || done >= total_bytes || half_pages == 0 {
        return 0;
    }
    let rem = total_bytes - done;
    let eff_max = if use_ce_pipe != 0 {
        if done == 0 {
            if total_bytes <= (8 << 20) {
                524_288u64
            } else {
                1_048_576u64
            }
        } else {
            4_194_304u64
        }
    } else {
        max_chunk
    };
    let chunk = rem.min(eff_max);
    let xfer_bytes = if use_ce != 0 { chunk } else { chunk & !15u64 };
    if xfer_bytes == 0 {
        return 0;
    }
    let n_pages_u64 = ((page_off as u64)
        .saturating_add(xfer_bytes)
        .saturating_add(GCL_PG_MASK))
        >> 12;
    if n_pages_u64 == 0 || n_pages_u64 > half_pages || n_pages_u64 > (total_pages as u64) {
        return 0;
    }
    let n_pages = n_pages_u64 as u32;
    let (base_slot, next_cursor, next_half_idx) = if use_ce_pipe != 0 {
        ((half_idx & 1) * half_pages, cur_cursor, half_idx.wrapping_add(1))
    } else {
        let start = if cur_cursor.saturating_add(n_pages) > total_pages {
            0
        } else {
            cur_cursor
        };
        (start as u64, start.saturating_add(n_pages), half_idx)
    };
    let host_va = staging_va_base
        .wrapping_add(base_slot.wrapping_mul(GCL_PG))
        .wrapping_add(page_off as u64);
    let vram_va = gpu_va.wrapping_add(gpu_off).wrapping_add(done);
    let (src_va, dst_va) = if is_write != 0 {
        (host_va, vram_va)
    } else {
        (vram_va, host_va)
    };
    unsafe {
        out.write(GclRsCeVramChunkPlan {
            xfer_bytes,
            n_pages,
            next_cursor,
            base_slot,
            next_half_idx,
            src_va,
            dst_va,
        });
    }
    1
}

/// Decide whether D2D copy should use hardware Copy Engine vs SM copy kernel.
/// Non-GA10x architectures (Turing, GA100, Hopper, Ada, Blackwell) always prefer HW CE.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_ce_should_use_hw_ce(
    boot0: u32,
    ce_ready: u32,
    ce_disabled: u32,
    prefer_ce: u32,
    src_va: u64,
    dst_va: u64,
    bytes: u64,
) -> u32 {
    if ce_ready == 0 || ce_disabled != 0 {
        return 0;
    }
    let use_hw = prefer_ce != 0
        || !is_ampere_ga10x(boot0)
        || bytes <= (256 * 1024)
        || ((src_va | dst_va | bytes) & 15) != 0;
    u32::from(use_hw)
}

/// Validate `GCL6_OP_MEDIA_SUBMIT` engine selector, diagnostic mode, word bounds, and
/// optional `SET_OBJECT` media class header (Turing..Blackwell NVDEC/NVENC classes).
///
/// # Safety
/// `words` must point to at least `word_count` readable `u32` words when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ce_media_validate_submit(
    engine: u64,
    mode: u64,
    words: *const u32,
    word_count: u32,
) -> u32 {
    if engine > 1 || mode > 3 || words.is_null() || word_count == 0 || word_count > 512 {
        return 0;
    }
    let w0 = unsafe { words.read() };
    let inc = w0 >> 29;
    let subch = (w0 >> 13) & 7;
    let method = w0 & 0x1fff;
    let count = (w0 >> 16) & 0x1fff;
    if (inc == 1 || inc == 3) && subch == 5 && method == 0 && count >= 1 {
        if word_count < 2 {
            return 0;
        }
        let cls = unsafe { words.add(1).read() };
        let valid_cls = if engine == 0 {
            matches!(cls, 0xc4b0 | 0xc6b0 | 0xc7b0 | 0xc8b0 | 0xc9b0 | 0xcbb0)
        } else {
            matches!(cls, 0xc4b7 | 0xc7b7 | 0xc9b7 | 0xcbb7)
        };
        if !valid_cls {
            return 0;
        }
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tlb_inv_plan_user_and_bar1_across_archs() {
        let mut plan = GclRsTlbInvPlan::default();
        // User VASpace PDB invalidate
        let ok = unsafe { gcl_rs_ce_mmu_tlb_inv_plan(0x1_2345_6000, 0x1720_00a1, 0, 0, 0, &mut plan) };
        assert_eq!(ok, 1);
        assert_eq!(plan.inv_cmd, 0x8000_0001);
        assert_eq!(plan.write_pdb, 1);
        assert_eq!(plan.ampere_rebind, 0);
        assert_eq!(plan.inv_pdb, (((0x12_3456u32 & 0x0fff_ffff) << 4) | 2));

        // BAR1 across Turing (0x162), Ampere GA102 (0x172), Ada (0x192), Hopper (0x180), Blackwell (0x1a0)
        for (boot0, expect_rebind, expect_cmd) in [
            (0x1620_00a1u32, 0u32, 0x8000_0001 | (1 << 2) | (1 << 6) | (1 << 9)),
            (0x1720_00a1u32, 1u32, 0x8000_0001 | (1 << 2) | (2 << 15)),
            (0x1800_00a1u32, 0u32, 0x8000_0003),
            (0x1920_00a1u32, 0u32, 0x8000_0003),
            (0x1a00_00a1u32, 0u32, 0x8000_0003),
        ] {
            let ok = unsafe {
                gcl_rs_ce_mmu_tlb_inv_plan(0x2_0000_0000, boot0, 1, 0, 0, &mut plan)
            };
            assert_eq!(ok, 1);
            assert_eq!(plan.ampere_rebind, expect_rebind);
            assert_eq!(plan.inv_cmd, expect_cmd);
        }
    }

    #[test]
    fn classify_va_range_small_big_and_invalid() {
        let mut plan = GclRsVaRangePlan::default();
        let user_base = 0x80_4040_0000u64;
        let big_base = 0x81_0000_0000u64;
        assert_eq!(
            unsafe {
                gcl_rs_ce_mmu_classify_va_range(
                    user_base + 0x2000,
                    8192,
                    1,
                    user_base,
                    254,
                    big_base,
                    1024 * 1024,
                    &mut plan,
                )
            },
            GCL_RS_VA_SMALL_USER
        );
        assert_eq!(plan.start_page, 2);
        assert_eq!(plan.page_count, 2);

        assert_eq!(
            unsafe {
                gcl_rs_ce_mmu_classify_va_range(
                    big_base + (512 * 4096),
                    4 * 1024 * 1024,
                    1,
                    user_base,
                    254,
                    big_base,
                    1024 * 1024,
                    &mut plan,
                )
            },
            GCL_RS_VA_BIG_PDE1
        );
        assert_eq!(plan.first_pt, 1);
        assert_eq!(plan.last_pt, 2);

        // Unaligned rejected when require_aligned != 0
        assert_eq!(
            unsafe {
                gcl_rs_ce_mmu_classify_va_range(
                    user_base + 4,
                    4096,
                    1,
                    user_base,
                    254,
                    big_base,
                    1024 * 1024,
                    &mut plan,
                )
            },
            GCL_RS_VA_INVALID
        );
    }

    #[test]
    fn fill_user_pts_and_big_range_2m_huge_and_4k() {
        #[repr(C)]
        struct FakeDma {
            handle: usize,
            cpu: *mut u64,
            pa: u64,
            bytes: usize,
        }
        let mut pt0 = [0u64; 512];
        let user_pts = [FakeDma {
            handle: 0,
            cpu: pt0.as_mut_ptr(),
            pa: 0x1000,
            bytes: 4096,
        }];
        let pfns = [0x10u64, 0x11u64, 0x12u64];
        let ok = unsafe {
            gcl_rs_ce_mmu_fill_user_pts(
                user_pts.as_ptr() as *const u8,
                core::mem::size_of::<FakeDma>() as u32,
                core::mem::offset_of!(FakeDma, cpu) as u32,
                1,
                4,
                3,
                pfns.as_ptr(),
                0,
                GCL_RS_MMU_MODE_PFN_SYS,
            )
        };
        assert_eq!(ok, 1);
        assert_eq!(pt0[4], gcl_mmu_pte_sys(0x10000));
        assert_eq!(pt0[6], gcl_mmu_pte_sys(0x12000));

        // Big range 2 MiB huge leaf
        let mut pde0 = [0u64; 512];
        let big_pde0 = [FakeDma {
            handle: 0,
            cpu: pde0.as_mut_ptr(),
            pa: 0x2000,
            bytes: 4096,
        }];
        let big_pts_arr: [*const u8; 1] = [core::ptr::null()];
        let ok2 = unsafe {
            gcl_rs_ce_mmu_fill_big_range(
                big_pde0.as_ptr() as *const u8,
                big_pts_arr.as_ptr(),
                core::mem::size_of::<FakeDma>() as u32,
                core::mem::offset_of!(FakeDma, cpu) as u32,
                1,
                0,
                512,
                0x40_0000,
                GCL_RS_MMU_MODE_VID,
            )
        };
        assert_eq!(ok2, 1);
        assert_eq!(pde0[0], gcl_mmu_pte_vid(0x40_0000));
        assert_eq!(pde0[1], 0);
    }

    #[test]
    fn ce_channel_and_descriptors_universal() {
        let inp = GclRsCeChannelIn {
            hw_ready: 1,
            ce_ready: 1,
            ce_disabled: 0,
            ce2_ready: 1,
            ce2_disabled: 0,
            ce2_ring_ready: 1,
            ce2_doorbell: 0x8001_0002,
            boot0: 0x1a00_00a1, // Blackwell
            copy_class: 0,
            ce2_runlist: 3,
            gr_runlist: 0,
            async_mode: 1,
            ring_slot: 5,
            pad0: 0,
            ce2_userd_pa: 0x10_0000,
            gr_userd_pa: 0x20_0000,
        };
        let mut out = GclRsCeChannelOut::default();
        assert_eq!(unsafe { gcl_rs_ce_select_channel(&inp, &mut out) }, 1);
        assert_eq!(out.use_ce2, 1);
        assert_eq!(out.copy_class, 0xc9b5); // Blackwell CE class
        assert_eq!(out.doorbell_val, 0x0001_0002);
        assert_eq!(out.needs_db_probe, 0);

        let mut pb = [0u32; 64];
        let mut next_done = 0u64;
        let nw = unsafe {
            gcl_rs_ce_build_linear_desc(
                pb.as_mut_ptr(),
                64,
                0x1a00_00a1,
                0,
                0x1000_0000,
                0x2000_0000,
                4096,
                0,
                64,
                out.va_sem,
                7,
                0,
                1,
                GCL_CTRL_VA_BASE + 12 * GCL_PG,
                3,
                &mut next_done,
            )
        };
        assert!(nw > 10);
        assert_eq!(next_done, 4096);
        assert_eq!(pb[7], 0xc9b5); // SET_OBJECT class after 6-word GR acquire
    }

    #[test]
    fn media_submit_validation_checks_bounds_and_classes() {
        let valid_nvdec = [(1u32 << 29) | (1u32 << 16) | (5u32 << 13), 0xc7b0];
        let valid_nvenc = [(1u32 << 29) | (1u32 << 16) | (5u32 << 13), 0xc9b7];
        let bad_class = [(1u32 << 29) | (1u32 << 16) | (5u32 << 13), 0xdead];
        unsafe {
            assert_eq!(gcl_rs_ce_media_validate_submit(0, 0, valid_nvdec.as_ptr(), 2), 1);
            assert_eq!(gcl_rs_ce_media_validate_submit(1, 0, valid_nvenc.as_ptr(), 2), 1);
            // Mismatched engine (NVENC class on NVDEC engine)
            assert_eq!(gcl_rs_ce_media_validate_submit(0, 0, valid_nvenc.as_ptr(), 2), 0);
            assert_eq!(gcl_rs_ce_media_validate_submit(0, 0, bad_class.as_ptr(), 2), 0);
            // Invalid engine or mode
            assert_eq!(gcl_rs_ce_media_validate_submit(2, 0, valid_nvdec.as_ptr(), 2), 0);
            assert_eq!(gcl_rs_ce_media_validate_submit(0, 4, valid_nvdec.as_ptr(), 2), 0);
        }
    }
}
