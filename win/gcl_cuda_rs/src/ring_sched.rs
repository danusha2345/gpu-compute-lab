//! Pure `no_std` userspace GPFIFO ring scheduler and eligibility planner.
//!
//! Mirrors `win/gcl_kmdf/gcl_nvcuda.c` lines 824-825 and 885-1127 bit-for-bit.

pub const GCL_UM_MAX_BATCH: u32 = 32;
pub const GCL_UM_SLOTS: u32 = 64;
pub const GCL_UM_PUSH_SLOTS: u32 = 32;
pub const GCL_UM_MAX_SLOTS: u32 = 1024;
pub const GCL_UM_MAX_PUSH_SLOTS: u32 = 256;
pub const GCL_UM_EXT_CB_SLOTS: u32 = 64;
pub const GCL_UM_LMEM_MAX_RAW: u32 = 0x00FF_FDA0;
pub const GCL_UM_PROG_COPY: u32 = 0xFFFF;
pub const GCL_UM_WAIT_MS_DEFAULT: u32 = 3000;
pub const GCL_UM_WAIT_MS_EXT_CB: u32 = 10_000;

pub const UM_OK: u32 = 0;
pub const UM_REJ_N32: u32 = 1;
pub const UM_REJ_TLB_DIRTY: u32 = 2;
pub const UM_REJ_PRECOND: u32 = 3;
pub const UM_REJ_LMEM_OVERFLOW: u32 = 4;
pub const UM_REJ_NOCODE: u32 = 5;
pub const UM_REJ_NOLM: u32 = 6;
pub const UM_REJ_PARAM_BYTES: u32 = 7;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct UmBatchItemMeta {
    pub lmem_bytes: u32,
    pub prog_id: u32,
    pub param_bytes: u32,
    pub pad: u32,
    pub code_va: u64,
    pub ext_cb_va: u64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct UmPrecond {
    pub no_um_env: u32,
    pub um_ready: u32,
    pub push_va: u64,
    pub push_bytes: u32,
    pub cb_bytes: u32,
    pub qmd_bytes: u32,
    pub um_userd_sel: u32,
    pub state_userd_sel: u32,
    pub state_flags: u32,
    pub lmem_per_thr: u32,
    pub copy_regs: u32,
    pub lmem_va: u64,
    pub copy_code_va: u64,
    pub n_items: u32,
    pub pad: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct UmEligibility {
    pub can_um: u32,
    pub reject_code: u32,
    pub reject_idx: u32,
    pub need_ext_sync: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct UmRingState {
    pub ring_epoch: u64,
    pub slot_cursor: u32,
    pub push_cursor: u32,
    pub last_bt0: u32,
    pub last_bt1: u32,
    pub ext_cb_cursor: u32,
    pub pad: u32,
    pub slot_tag: [u32; 1024],
    pub push_tag: [u32; 256],
    pub ext_cb_tag: [u32; 64],
}

impl Default for UmRingState {
    fn default() -> Self {
        Self {
            ring_epoch: 0,
            slot_cursor: 0,
            push_cursor: 0,
            last_bt0: 0,
            last_bt1: 0,
            ext_cb_cursor: 0,
            pad: 0,
            slot_tag: [0; 1024],
            push_tag: [0; 256],
            ext_cb_tag: [0; 64],
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct UmBatchAlloc {
    pub slot_base: u32,
    pub push_slot: u32,
    pub wait_tag: u32,
    pub max_wait_ms: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct UmTagStep {
    pub tag: u32,
    pub put_idx: u32,
    pub next_put: u32,
    pub wrapped: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct UmCommitOut {
    pub state_bank_flag: u32,
    pub update_bt0: u32,
    pub update_bt1: u32,
    pub new_slot_cursor: u32,
    pub new_push_cursor: u32,
    pub tag: u32,
}

pub const GCL_H2D_RING_FLG_UM_READY: u32 = 1 << 0;
pub const GCL_H2D_RING_FLG_HAS_SEM: u32 = 1 << 1;
pub const GCL_H2D_RING_FLG_TRACK_BANK: u32 = 1 << 2;

pub const GCL_H2D_RING_SYNC_NONE: u32 = 0;
pub const GCL_H2D_RING_SYNC_GR_TAG: u32 = 1;
pub const GCL_H2D_RING_SYNC_UNTRACKED: u32 = 2;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct H2dRingAllocIn {
    pub cur_bank: u32,
    pub cur_off: u32,
    pub bank_bytes: u32,
    pub flags: u32,
    pub req_bytes: u64,
    pub ce2_tag: [u32; 2],
    pub gr_tag: [u32; 2],
    pub sem_cur: u32,
    pub pad: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct H2dRingAllocOut {
    pub ok: u32,
    pub wrapped: u32,
    pub bank: u32,
    pub offset_in_bank: u32,
    pub rel_offset: u32,
    pub aligned_bytes: u32,
    pub next_off: u32,
    pub wait_ce2_tag: u32,
    pub need_gr_sync: u32,
    pub clear_gr_tag: u32,
    pub invalidate_l1_l2: u32,
    pub pad: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct W32AppendPlan {
    pub ok: u32,
    pub flush_before: u32,
    pub start_idx: u32,
    pub new_cnt: u32,
    pub flush_after: u32,
    pub pad: u32,
}

/// Typed `#[repr(C)]` layout of the shared 32-dword `um_state` block at `sem_va + 0x100`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct UmState {
    pub tag: u32,
    pub gp_put: u32,
    pub um_active: u32,
    pub userd_sel: u32,
    pub flags: u32,
    pub bank: u32,
    pub bt0: u32,
    pub bt1: u32,
    pub last_um_tag: u32,
    pub cb3_bytes: u32,
    pub cb4_bytes: u32,
    pub rsvd11: u32,
    pub lmem_va_lo: u32,
    pub lmem_va_hi: u32,
    pub lmem_tpc_lo: u32,
    pub lmem_tpc_hi: u32,
    pub lmem_per_thr: u32,
    pub ce2_pend: u32,
    pub ce2_synced: u32,
    pub gr_flags: u32,
    pub compute_class: u32,
    pub copy_regs: u32,
    pub copy_code_lo: u32,
    pub copy_code_hi: u32,
    pub tex_flags: u32,
    pub rsvd25_28: [u32; 4],
    pub max_smem: u32,
    pub state_init: u32,
    pub wfi_done: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GpfifoPublishIn {
    pub pb_va: u64,
    pub pb_words: u32,
    pub gp_put: u32,
    pub gp_count: u32,
    pub pad: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GpfifoPublishOut {
    pub entry: u64,
    pub slot_idx: u32,
    pub next_gp_put: u32,
    pub ok: u32,
    pub pad: u32,
}

const _: () = {
    assert!(core::mem::size_of::<UmBatchItemMeta>() == 32);
    assert!(core::mem::size_of::<UmPrecond>() == 72);
    assert!(core::mem::size_of::<UmEligibility>() == 16);
    assert!(core::mem::size_of::<UmRingState>() == 5408);
    assert!(core::mem::size_of::<UmBatchAlloc>() == 16);
    assert!(core::mem::size_of::<UmTagStep>() == 16);
    assert!(core::mem::size_of::<UmCommitOut>() == 24);
    assert!(core::mem::size_of::<H2dRingAllocIn>() == 48);
    assert!(core::mem::size_of::<H2dRingAllocOut>() == 48);
    assert!(core::mem::size_of::<W32AppendPlan>() == 24);
    assert!(core::mem::size_of::<UmState>() == 128);
    assert!(core::mem::size_of::<GpfifoPublishIn>() == 24);
    assert!(core::mem::size_of::<GpfifoPublishOut>() == 24);
};

/// Evaluates batch-level and per-item eligibility for zero-syscall UM GPFIFO launch.
///
/// Mirrors `gcl_nvcuda.c` lines 885-928.
pub fn check_um_eligible(pre: &UmPrecond, items: &[UmBatchItemMeta]) -> UmEligibility {
    let n = pre.n_items;
    if n == 0 || (n as usize) > items.len() {
        return UmEligibility {
            can_um: 0,
            reject_code: UM_REJ_PRECOND,
            reject_idx: 0,
            need_ext_sync: 0,
        };
    }
    if n > GCL_UM_MAX_BATCH {
        return UmEligibility {
            can_um: 0,
            reject_code: UM_REJ_N32,
            reject_idx: 0,
            need_ext_sync: 0,
        };
    }
    if pre.no_um_env != 0
        || pre.um_ready == 0
        || pre.push_va == 0
        || pre.push_bytes < 8192
        || pre.cb_bytes < (64 * 8192)
        || pre.qmd_bytes < (64 * 4096)
    {
        return UmEligibility {
            can_um: 0,
            reject_code: UM_REJ_PRECOND,
            reject_idx: 0,
            need_ext_sync: 0,
        };
    }

    let slice = &items[..n as usize];
    if (pre.state_flags & 1) != 0 {
        let mut need_ext_sync = 0u32;
        for it in slice {
            if it.ext_cb_va != 0 {
                need_ext_sync = 1;
                break;
            }
        }
        return UmEligibility {
            can_um: 0,
            reject_code: UM_REJ_TLB_DIRTY,
            reject_idx: 0,
            need_ext_sync,
        };
    }

    if pre.state_userd_sel != pre.um_userd_sel {
        return UmEligibility {
            can_um: 0,
            reject_code: UM_REJ_PRECOND,
            reject_idx: 0,
            need_ext_sync: 0,
        };
    }

    for (idx, it) in slice.iter().enumerate() {
        let lb = it.lmem_bytes;
        if lb > GCL_UM_LMEM_MAX_RAW {
            return UmEligibility {
                can_um: 0,
                reject_code: UM_REJ_LMEM_OVERFLOW,
                reject_idx: idx as u32,
                need_ext_sync: 0,
            };
        }
        let lneed = if lb != 0 { (lb + 0x240 + 31) & !31 } else { 0 };
        let is_copy = it.prog_id == GCL_UM_PROG_COPY;
        let no_code = (is_copy && (pre.copy_regs == 0 || pre.copy_code_va == 0))
            || (!is_copy && it.code_va == 0);
        if no_code {
            return UmEligibility {
                can_um: 0,
                reject_code: UM_REJ_NOCODE,
                reject_idx: idx as u32,
                need_ext_sync: 0,
            };
        }
        if lneed != 0 && (pre.lmem_va == 0 || lneed > pre.lmem_per_thr) {
            return UmEligibility {
                can_um: 0,
                reject_code: UM_REJ_NOLM,
                reject_idx: idx as u32,
                need_ext_sync: 0,
            };
        }
        if it.param_bytes > 4096 && it.ext_cb_va == 0 {
            return UmEligibility {
                can_um: 0,
                reject_code: UM_REJ_PARAM_BYTES,
                reject_idx: idx as u32,
                need_ext_sync: 0,
            };
        }
    }

    UmEligibility {
        can_um: 1,
        reject_code: UM_OK,
        reject_idx: 0,
        need_ext_sync: 0,
    }
}

#[inline]
fn reset_ring_tags(st: &mut UmRingState) {
    st.slot_cursor = 0;
    st.push_cursor = 0;
    st.last_bt0 = 0;
    st.last_bt1 = 0;
    st.slot_tag.fill(0);
    st.push_tag.fill(0);
}

/// Synchronizes ring epoch / bank tags from `um_state`, allocates contiguous QMD/CB0 slots
/// and a pushbuf slot, and computes the maximum wraparound-aware `wait_tag`.
///
/// Supports both the legacy 64/32 KMD ring (`shared_kmd_banks = true`) and the extended
/// 1024/256 pinned UVA ring (`shared_kmd_banks = false`).
#[allow(clippy::too_many_arguments)]
pub fn prepare_batch_ex(
    st: &mut UmRingState,
    um_epoch: u64,
    state_tag: u32,
    bt0: u32,
    bt1: u32,
    n: u32,
    has_ext_cb: bool,
    cap_slots: u32,
    cap_push: u32,
    shared_kmd_banks: bool,
) -> UmBatchAlloc {
    let cap_slots = if cap_slots == 0 || cap_slots > GCL_UM_MAX_SLOTS {
        GCL_UM_SLOTS
    } else {
        cap_slots
    };
    let cap_push = if cap_push == 0 || cap_push > GCL_UM_MAX_PUSH_SLOTS {
        GCL_UM_PUSH_SLOTS
    } else {
        cap_push
    };

    if st.ring_epoch != um_epoch {
        reset_ring_tags(st);
        st.ring_epoch = um_epoch;
    }
    if state_tag == 0 {
        reset_ring_tags(st);
    } else if shared_kmd_banks {
        if bt0 != st.last_bt0 {
            if bt0 != 0 {
                for k in 0..32usize {
                    let cur = st.slot_tag[k];
                    if cur == 0 || (bt0.wrapping_sub(cur) as i32) > 0 {
                        st.slot_tag[k] = bt0;
                    }
                }
                for k in 0..16usize {
                    let cur = st.push_tag[k];
                    if cur == 0 || (bt0.wrapping_sub(cur) as i32) > 0 {
                        st.push_tag[k] = bt0;
                    }
                }
            }
            st.last_bt0 = bt0;
        }
        if bt1 != st.last_bt1 {
            if bt1 != 0 {
                for k in 32..64usize {
                    let cur = st.slot_tag[k];
                    if cur == 0 || (bt1.wrapping_sub(cur) as i32) > 0 {
                        st.slot_tag[k] = bt1;
                    }
                }
                for k in 16..32usize {
                    let cur = st.push_tag[k];
                    if cur == 0 || (bt1.wrapping_sub(cur) as i32) > 0 {
                        st.push_tag[k] = bt1;
                    }
                }
            }
            st.last_bt1 = bt1;
        }
    }

    let n_clamped = if n > cap_slots { cap_slots } else { n };
    let mut slot_base = if st.slot_cursor >= cap_slots {
        0
    } else {
        st.slot_cursor
    };
    if slot_base.saturating_add(n_clamped) > cap_slots {
        slot_base = 0;
    }
    let push_slot = st.push_cursor % cap_push;
    let mut wait_tag = st.push_tag[push_slot as usize];
    for s in 0..n_clamped {
        let st_tag = st.slot_tag[(slot_base + s) as usize];
        if st_tag != 0 && (wait_tag == 0 || (st_tag.wrapping_sub(wait_tag) as i32) > 0) {
            wait_tag = st_tag;
        }
    }
    let max_wait_ms = if has_ext_cb {
        GCL_UM_WAIT_MS_EXT_CB
    } else {
        GCL_UM_WAIT_MS_DEFAULT
    };

    UmBatchAlloc {
        slot_base,
        push_slot,
        wait_tag,
        max_wait_ms,
    }
}

/// Legacy 64/32 KMD ring wrapper around `prepare_batch_ex`.
pub fn prepare_batch(
    st: &mut UmRingState,
    um_epoch: u64,
    state_tag: u32,
    bt0: u32,
    bt1: u32,
    n: u32,
    has_ext_cb: bool,
) -> UmBatchAlloc {
    prepare_batch_ex(
        st,
        um_epoch,
        state_tag,
        bt0,
        bt1,
        n,
        has_ext_cb,
        GCL_UM_SLOTS,
        GCL_UM_PUSH_SLOTS,
        true,
    )
}

/// Advances the monotonic UM semaphore tag and GPFIFO ring PUT index.
/// On 32-bit wraparound (`prev_tag == u32::MAX`), resets tag to `1`, clears
/// `slot_tag` and `push_tag`, and sets `wrapped = 1` so the caller zeroes `*sem`.
///
/// Mirrors `gcl_nvcuda.c` lines 1016-1029 and 1106.
pub fn step_tag(st: &mut UmRingState, prev_tag: u32, cur_put: u32) -> UmTagStep {
    let mut tag = prev_tag.wrapping_add(1);
    let put_idx = cur_put & 511;
    let next_put = (put_idx + 1) & 511;
    let wrapped = if tag == 0 {
        tag = 1;
        st.slot_tag.fill(0);
        st.push_tag.fill(0);
        1
    } else {
        0
    };
    UmTagStep {
        tag,
        put_idx,
        next_put,
        wrapped,
    }
}

/// Commits slot/push/ext_cb tags and advances cursors after doorbell ring preparation.
///
/// Supports both the legacy 64/32 KMD ring (`shared_kmd_banks = true`) and the extended
/// 1024/256 pinned UVA ring (`shared_kmd_banks = false`).
#[allow(clippy::too_many_arguments)]
pub fn commit_batch_ex(
    st: &mut UmRingState,
    slot_base: u32,
    push_slot: u32,
    n: u32,
    tag: u32,
    ext_cb_slots: &[i32],
    cap_slots: u32,
    cap_push: u32,
    shared_kmd_banks: bool,
) -> UmCommitOut {
    let cap_slots = if cap_slots == 0 || cap_slots > GCL_UM_MAX_SLOTS {
        GCL_UM_SLOTS
    } else {
        cap_slots
    };
    let cap_push = if cap_push == 0 || cap_push > GCL_UM_MAX_PUSH_SLOTS {
        GCL_UM_PUSH_SLOTS
    } else {
        cap_push
    };

    for s in 0..n {
        let idx = slot_base.saturating_add(s);
        if idx < cap_slots {
            st.slot_tag[idx as usize] = tag;
        }
    }
    if push_slot < cap_push {
        st.push_tag[push_slot as usize] = tag;
    }
    let ext_n = if (n as usize) < ext_cb_slots.len() {
        n as usize
    } else {
        ext_cb_slots.len()
    };
    for &eslot in &ext_cb_slots[..ext_n] {
        if eslot >= 0 && (eslot as u32) < GCL_UM_EXT_CB_SLOTS {
            st.ext_cb_tag[eslot as usize] = tag;
        }
    }

    let new_slot_cursor = slot_base.wrapping_add(n) % cap_slots;
    let new_push_cursor = push_slot.wrapping_add(1) % cap_push;
    st.slot_cursor = new_slot_cursor;
    st.push_cursor = new_push_cursor;

    let (state_bank_flag, update_bt0, update_bt1) = if shared_kmd_banks {
        let sbf = if slot_base < 32 { 1 } else { 0 };
        let u0 = if slot_base < 32 || push_slot < 16 { 1 } else { 0 };
        let u1 = if slot_base.saturating_add(n) > 32 || push_slot >= 16 {
            1
        } else {
            0
        };
        if u0 != 0 {
            st.last_bt0 = tag;
        }
        if u1 != 0 {
            st.last_bt1 = tag;
        }
        (sbf, u0, u1)
    } else {
        (0, 0, 0)
    };

    UmCommitOut {
        state_bank_flag,
        update_bt0,
        update_bt1,
        new_slot_cursor,
        new_push_cursor,
        tag,
    }
}

/// Legacy 64/32 KMD ring wrapper around `commit_batch_ex`.
pub fn commit_batch(
    st: &mut UmRingState,
    slot_base: u32,
    push_slot: u32,
    n: u32,
    tag: u32,
    ext_cb_slots: &[i32],
) -> UmCommitOut {
    commit_batch_ex(
        st,
        slot_base,
        push_slot,
        n,
        tag,
        ext_cb_slots,
        GCL_UM_SLOTS,
        GCL_UM_PUSH_SLOTS,
        true,
    )
}

/// Allocates the next extended CB0 slot (mod 64) and returns `(slot, wait_tag)`.
///
/// Mirrors `gcl_nvcuda.c` lines 824-825.
pub fn alloc_ext_cb_slot(st: &mut UmRingState) -> (u32, u32) {
    let eslot = st.ext_cb_cursor & (GCL_UM_EXT_CB_SLOTS - 1);
    st.ext_cb_cursor = st.ext_cb_cursor.wrapping_add(1);
    let wt = st.ext_cb_tag[eslot as usize];
    (eslot, wt)
}

/// Plans a 16-byte-aligned allocation from the 2-bank pinned UVA H2D snapshot ring.
///
/// Picks the active bank if `cur_off + aligned_n <= bank_bytes`, otherwise wraps to
/// `next_bank = (cur_bank ^ 1) & 1` and reports exact CE2 wait tag, GR sync requirement,
/// tag clear, L1/L2 invalidation, and byte offsets.
pub fn h2d_ring_plan_alloc(inp: &H2dRingAllocIn) -> H2dRingAllocOut {
    let bank_bytes = inp.bank_bytes;
    if bank_bytes == 0 || inp.req_bytes == 0 {
        return H2dRingAllocOut::default();
    }
    let aligned_u64 = match inp.req_bytes.checked_add(15) {
        Some(v) => v & !15u64,
        None => return H2dRingAllocOut::default(),
    };
    if aligned_u64 == 0 || aligned_u64 > (bank_bytes as u64) {
        return H2dRingAllocOut::default();
    }
    let aligned_bytes = aligned_u64 as u32;
    let cur_bank = inp.cur_bank & 1;

    if (inp.cur_off as u64) + aligned_u64 <= (bank_bytes as u64) {
        let rel_offset = match cur_bank.checked_mul(bank_bytes).and_then(|b| b.checked_add(inp.cur_off)) {
            Some(v) => v,
            None => return H2dRingAllocOut::default(),
        };
        return H2dRingAllocOut {
            ok: 1,
            wrapped: 0,
            bank: cur_bank,
            offset_in_bank: inp.cur_off,
            rel_offset,
            aligned_bytes,
            next_off: inp.cur_off + aligned_bytes,
            wait_ce2_tag: 0,
            need_gr_sync: GCL_H2D_RING_SYNC_NONE,
            clear_gr_tag: 0,
            invalidate_l1_l2: 0,
            pad: 0,
        };
    }

    let next_bank = cur_bank ^ 1;
    let rel_offset = match next_bank.checked_mul(bank_bytes) {
        Some(v) => v,
        None => return H2dRingAllocOut::default(),
    };
    let um_ready = (inp.flags & GCL_H2D_RING_FLG_UM_READY) != 0;
    let has_sem = (inp.flags & GCL_H2D_RING_FLG_HAS_SEM) != 0;
    let track_bank = (inp.flags & GCL_H2D_RING_FLG_TRACK_BANK) != 0;

    let ce2_t = inp.ce2_tag[next_bank as usize];
    let wait_ce2_tag = if um_ready && ce2_t != 0 { ce2_t } else { 0 };

    let gr_t = inp.gr_tag[next_bank as usize];
    let (need_gr_sync, clear_gr_tag) = if gr_t != 0 {
        let gr_done = um_ready && has_sem && (inp.sem_cur.wrapping_sub(gr_t) as i32) >= 0;
        if gr_done {
            (GCL_H2D_RING_SYNC_NONE, 1)
        } else {
            (GCL_H2D_RING_SYNC_GR_TAG, 1)
        }
    } else if !track_bank {
        (GCL_H2D_RING_SYNC_UNTRACKED, 0)
    } else {
        (GCL_H2D_RING_SYNC_NONE, 0)
    };

    H2dRingAllocOut {
        ok: 1,
        wrapped: 1,
        bank: next_bank,
        offset_in_bank: 0,
        rel_offset,
        aligned_bytes,
        next_off: aligned_bytes,
        wait_ce2_tag,
        need_gr_sync,
        clear_gr_tag,
        invalidate_l1_l2: if um_ready { 1 } else { 0 },
        pad: 0,
    }
}

/// Plans an append of `add_cnt` 32-bit inline writes into the W32 staging queue of capacity `cap`.
pub fn w32_plan_append(cur_cnt: u32, add_cnt: u32, cap: u32) -> W32AppendPlan {
    if cap == 0 || add_cnt == 0 || add_cnt > cap {
        return W32AppendPlan::default();
    }
    let (flush_before, start_idx, new_cnt) = if cur_cnt.saturating_add(add_cnt) > cap {
        (1, 0, add_cnt)
    } else {
        (0, cur_cnt, cur_cnt + add_cnt)
    };
    let flush_after = if new_cnt >= cap { 1 } else { 0 };
    W32AppendPlan {
        ok: 1,
        flush_before,
        start_idx,
        new_cnt,
        flush_after,
        pad: 0,
    }
}

/// Validates power-of-two `gp_count`, encodes the 64-bit GPFIFO entry (`pb_va | (pb_words << 42)`
/// matching `pushbuf::gpfifo_entry`), and computes the wrapped slot index and `next_gp_put`.
pub fn plan_gpfifo_publish(inp: &GpfifoPublishIn) -> GpfifoPublishOut {
    if inp.gp_count == 0 || !inp.gp_count.is_power_of_two() {
        return GpfifoPublishOut::default();
    }
    let mask = inp.gp_count - 1;
    let slot_idx = inp.gp_put & mask;
    let next_gp_put = slot_idx.wrapping_add(1) & mask;
    let entry = crate::pushbuf::gpfifo_entry(inp.pb_va, inp.pb_words);
    GpfifoPublishOut {
        entry,
        slot_idx,
        next_gp_put,
        ok: 1,
        pad: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_precond(n_items: u32) -> UmPrecond {
        UmPrecond {
            no_um_env: 0,
            um_ready: 1,
            push_va: 0x1000_0000,
            push_bytes: 8192,
            cb_bytes: 64 * 8192,
            qmd_bytes: 64 * 4096,
            um_userd_sel: 3,
            state_userd_sel: 3,
            state_flags: 0,
            lmem_per_thr: 4096,
            copy_regs: 32,
            lmem_va: 0x80_5000_0000,
            copy_code_va: 0x80_6000_0000,
            n_items,
            pad: 0,
        }
    }

    fn valid_item() -> UmBatchItemMeta {
        UmBatchItemMeta {
            lmem_bytes: 0,
            prog_id: 1,
            param_bytes: 256,
            pad: 0,
            code_va: 0x80_7000_0000,
            ext_cb_va: 0,
        }
    }

    #[test]
    fn eligibility_batch_preconditions_and_tlb_ext_sync() {
        let items = [valid_item(); 33];

        // n == 0 rejected
        let r = check_um_eligible(&valid_precond(0), &items);
        assert_eq!(r.can_um, 0);
        assert_eq!(r.reject_code, UM_REJ_PRECOND);

        // n > 32 -> UM_REJ_N32
        let r = check_um_eligible(&valid_precond(33), &items);
        assert_eq!(r.can_um, 0);
        assert_eq!(r.reject_code, UM_REJ_N32);

        // env disabled / not ready / small buffers / userd mismatch -> UM_REJ_PRECOND
        let mut p = valid_precond(1);
        p.no_um_env = 1;
        assert_eq!(check_um_eligible(&p, &items).reject_code, UM_REJ_PRECOND);

        let mut p = valid_precond(1);
        p.cb_bytes = 64 * 8192 - 1;
        assert_eq!(check_um_eligible(&p, &items).reject_code, UM_REJ_PRECOND);

        let mut p = valid_precond(1);
        p.state_userd_sel = 2;
        assert_eq!(check_um_eligible(&p, &items).reject_code, UM_REJ_PRECOND);

        // TLB dirty without ext_cb -> need_ext_sync == 0
        let mut p = valid_precond(2);
        p.state_flags = 1;
        let r = check_um_eligible(&p, &items);
        assert_eq!(r.can_um, 0);
        assert_eq!(r.reject_code, UM_REJ_TLB_DIRTY);
        assert_eq!(r.need_ext_sync, 0);

        // TLB dirty with ext_cb on item 1 -> need_ext_sync == 1
        let mut items_ext = [valid_item(); 2];
        items_ext[1].ext_cb_va = 0x80_9000_0000;
        let r = check_um_eligible(&p, &items_ext);
        assert_eq!(r.reject_code, UM_REJ_TLB_DIRTY);
        assert_eq!(r.need_ext_sync, 1);
    }

    #[test]
    fn eligibility_per_item_checks_and_precedence() {
        let p = valid_precond(2);

        // Valid batch (1 normal + 1 copy)
        let mut items = [valid_item(); 2];
        items[1].prog_id = GCL_UM_PROG_COPY;
        items[1].code_va = 0;
        let r = check_um_eligible(&p, &items);
        assert_eq!(r.can_um, 1);
        assert_eq!(r.reject_code, UM_OK);

        // LMEM raw overflow (> 0x00FF_FDA0)
        let mut items = [valid_item(); 2];
        items[1].lmem_bytes = GCL_UM_LMEM_MAX_RAW + 1;
        let r = check_um_eligible(&p, &items);
        assert_eq!(r.reject_code, UM_REJ_LMEM_OVERFLOW);
        assert_eq!(r.reject_idx, 1);

        // Missing code VA for non-copy kernel
        let mut items = [valid_item(); 2];
        items[1].code_va = 0;
        let r = check_um_eligible(&p, &items);
        assert_eq!(r.reject_code, UM_REJ_NOCODE);
        assert_eq!(r.reject_idx, 1);

        // Missing copy_code_va for copy kernel
        let mut p_nocopy = valid_precond(1);
        p_nocopy.copy_code_va = 0;
        let mut citem = [valid_item(); 1];
        citem[0].prog_id = GCL_UM_PROG_COPY;
        assert_eq!(check_um_eligible(&p_nocopy, &citem).reject_code, UM_REJ_NOCODE);

        // LMEM exceeds lmem_per_thr: (3521 + 0x240 + 31) & !31 = (4097 + 31) & !31 = 4128 > 4096
        let mut items = [valid_item(); 2];
        items[0].lmem_bytes = 3521;
        let r = check_um_eligible(&p, &items);
        assert_eq!(r.reject_code, UM_REJ_NOLM);
        assert_eq!(r.reject_idx, 0);

        // Exact boundary fits: (3520 + 0x240 + 31) & !31 = 4096 <= 4096
        items[0].lmem_bytes = 3520;
        assert_eq!(check_um_eligible(&p, &items).can_um, 1);

        // param_bytes > 4096 without ext_cb_va -> UM_REJ_PARAM_BYTES; with ext_cb_va -> OK
        items[1].param_bytes = 4097;
        let r = check_um_eligible(&p, &items);
        assert_eq!(r.reject_code, UM_REJ_PARAM_BYTES);
        assert_eq!(r.reject_idx, 1);
        items[1].ext_cb_va = 0x80_A000_0000;
        assert_eq!(check_um_eligible(&p, &items).can_um, 1);
    }

    #[test]
    fn prepare_batch_epoch_and_tag0_reset() {
        let mut st = UmRingState::default();
        st.ring_epoch = 1;
        st.slot_cursor = 17;
        st.push_cursor = 9;
        st.last_bt0 = 100;
        st.last_bt1 = 200;
        st.slot_tag[0] = 55;
        st.push_tag[0] = 66;

        // Epoch change resets everything and updates ring_epoch
        let a = prepare_batch(&mut st, 2, 10, 0, 0, 4, false);
        assert_eq!(st.ring_epoch, 2);
        assert_eq!(st.slot_cursor, 0);
        assert_eq!(st.push_cursor, 0);
        assert_eq!(a.slot_base, 0);
        assert_eq!(a.push_slot, 0);
        assert_eq!(a.wait_tag, 0);
        assert_eq!(a.max_wait_ms, GCL_UM_WAIT_MS_DEFAULT);

        // state_tag == 0 resets cursors and tags even on same epoch
        st.slot_cursor = 12;
        st.push_cursor = 5;
        st.slot_tag[0] = 77;
        st.push_tag[0] = 88;
        let a2 = prepare_batch(&mut st, 2, 0, 99, 100, 2, true);
        assert_eq!(a2.slot_base, 0);
        assert_eq!(a2.push_slot, 0);
        assert_eq!(a2.wait_tag, 0);
        assert_eq!(a2.max_wait_ms, GCL_UM_WAIT_MS_EXT_CB);
        assert_eq!(st.last_bt0, 0);
        assert_eq!(st.last_bt1, 0);
    }

    #[test]
    fn prepare_batch_bt0_bt1_wraparound_propagation() {
        let mut st = UmRingState::default();
        st.ring_epoch = 1;
        // Pre-seed bank 0 with tag near wraparound, and one newer tag past wraparound
        st.slot_tag[0] = u32::MAX - 2;
        st.slot_tag[1] = 5; // newer than 2 in signed wraparound!
        st.slot_tag[32] = 10;

        // bt0 = 2 (wrapped past u32::MAX): should update slot 0 (2 - (MAX-2) = +5 > 0)
        // and NOT overwrite slot 1 (2 - 5 = -3 < 0).
        // bt1 = 20: should update bank 1 slots [32..64) and push [16..32).
        let _ = prepare_batch(&mut st, 1, 20, 2, 20, 2, false);
        assert_eq!(st.slot_tag[0], 2);
        assert_eq!(st.slot_tag[1], 5);
        assert_eq!(st.slot_tag[31], 2);
        assert_eq!(st.push_tag[0], 2);
        assert_eq!(st.push_tag[15], 2);
        assert_eq!(st.slot_tag[32], 20);
        assert_eq!(st.slot_tag[63], 20);
        assert_eq!(st.push_tag[16], 20);
        assert_eq!(st.push_tag[31], 20);
        assert_eq!(st.last_bt0, 2);
        assert_eq!(st.last_bt1, 20);
    }

    #[test]
    fn prepare_batch_slot_wrap_and_wait_tag_max() {
        let mut st = UmRingState::default();
        st.ring_epoch = 1;
        st.slot_cursor = 60;
        st.push_cursor = 35; // 35 & 31 == 3
        st.push_tag[3] = u32::MAX - 1;
        st.slot_tag[0] = u32::MAX;
        st.slot_tag[1] = 3; // newest across wraparound!
        st.slot_tag[2] = 1;

        // 60 + 5 = 65 > 64 -> wraps slot_base to 0
        let a = prepare_batch(&mut st, 1, 10, 0, 0, 5, false);
        assert_eq!(a.slot_base, 0);
        assert_eq!(a.push_slot, 3);
        assert_eq!(a.wait_tag, 3);
    }

    #[test]
    fn step_tag_wraparound_and_commit_bank_flags() {
        let mut st = UmRingState::default();
        st.slot_tag[4] = 999;
        st.push_tag[2] = 888;

        // Normal step
        let s1 = step_tag(&mut st, 41, 511);
        assert_eq!(s1.tag, 42);
        assert_eq!(s1.put_idx, 511);
        assert_eq!(s1.next_put, 0);
        assert_eq!(s1.wrapped, 0);
        assert_eq!(st.slot_tag[4], 999);

        // Wraparound step (u32::MAX -> 0 -> 1, clears tags)
        let s2 = step_tag(&mut st, u32::MAX, 10);
        assert_eq!(s2.tag, 1);
        assert_eq!(s2.put_idx, 10);
        assert_eq!(s2.next_put, 11);
        assert_eq!(s2.wrapped, 1);
        assert_eq!(st.slot_tag[4], 0);
        assert_eq!(st.push_tag[2], 0);

        // Commit spanning bank 0 -> bank 1 boundary (slot_base = 30, n = 4 => 30..34)
        let ext = [-1, 7, -1, 63];
        let c = commit_batch(&mut st, 30, 15, 4, 50, &ext);
        assert_eq!(c.state_bank_flag, 1);
        assert_eq!(c.update_bt0, 1);
        assert_eq!(c.update_bt1, 1);
        assert_eq!(c.new_slot_cursor, 34);
        assert_eq!(c.new_push_cursor, 16);
        assert_eq!(st.last_bt0, 50);
        assert_eq!(st.last_bt1, 50);
        assert_eq!(st.slot_tag[30], 50);
        assert_eq!(st.slot_tag[33], 50);
        assert_eq!(st.push_tag[15], 50);
        assert_eq!(st.ext_cb_tag[7], 50);
        assert_eq!(st.ext_cb_tag[63], 50);

        // Commit strictly in bank 1 (slot_base = 34, n = 2, push_slot = 16)
        let c2 = commit_batch(&mut st, 34, 16, 2, 51, &[]);
        assert_eq!(c2.state_bank_flag, 0);
        assert_eq!(c2.update_bt0, 0);
        assert_eq!(c2.update_bt1, 1);
        assert_eq!(st.last_bt0, 50);
        assert_eq!(st.last_bt1, 51);
    }

    #[test]
    fn ext_cb_64_slot_wrap() {
        let mut st = UmRingState::default();
        st.ext_cb_tag[0] = 100;
        st.ext_cb_tag[63] = 200;

        for i in 0..64u32 {
            let (slot, wt) = alloc_ext_cb_slot(&mut st);
            assert_eq!(slot, i);
            if i == 0 {
                assert_eq!(wt, 100);
            } else if i == 63 {
                assert_eq!(wt, 200);
            } else {
                assert_eq!(wt, 0);
            }
        }
        // 65th call wraps to slot 0
        let (slot, wt) = alloc_ext_cb_slot(&mut st);
        assert_eq!(slot, 0);
        assert_eq!(wt, 100);
        assert_eq!(st.ext_cb_cursor, 65);
    }

    #[test]
    fn ext_ring_1024_256_wrap_and_no_kmd_bank_sync() {
        let mut st = UmRingState::default();
        st.ring_epoch = 1;

        // With shared_kmd_banks = false, bt0/bt1 from KMD must NOT pollute slot_tag/push_tag
        let a0 = prepare_batch_ex(&mut st, 1, 10, 777, 888, 32, false, 1024, 256, false);
        assert_eq!(a0.slot_base, 0);
        assert_eq!(a0.push_slot, 0);
        assert_eq!(a0.wait_tag, 0);
        assert_eq!(st.last_bt0, 0);
        assert_eq!(st.last_bt1, 0);
        assert_eq!(st.slot_tag[0], 0);
        assert_eq!(st.push_tag[0], 0);

        // Fill all 1024 slots in 32 batches of 32 slots each (tags 1..=32)
        for i in 0..32u32 {
            let a = prepare_batch_ex(&mut st, 1, i + 1, 999, 999, 32, false, 1024, 256, false);
            assert_eq!(a.slot_base, i * 32);
            assert_eq!(a.push_slot, i);
            assert_eq!(a.wait_tag, 0);
            let c = commit_batch_ex(&mut st, a.slot_base, a.push_slot, 32, i + 1, &[], 1024, 256, false);
            assert_eq!(c.state_bank_flag, 0);
            assert_eq!(c.update_bt0, 0);
            assert_eq!(c.update_bt1, 0);
            assert_eq!(c.new_slot_cursor, ((i + 1) * 32) % 1024);
            assert_eq!(c.new_push_cursor, (i + 1) % 256);
        }
        assert_eq!(st.slot_cursor, 0);
        assert_eq!(st.push_cursor, 32);
        assert_eq!(st.slot_tag[0], 1);
        assert_eq!(st.slot_tag[1023], 32);

        // 33rd batch wraps slot_base to 0 (wait_tag = 1 from slot_tag[0..32]), push_slot = 32
        let a_wrap = prepare_batch_ex(&mut st, 1, 32, 0, 0, 32, false, 1024, 256, false);
        assert_eq!(a_wrap.slot_base, 0);
        assert_eq!(a_wrap.push_slot, 32);
        assert_eq!(a_wrap.wait_tag, 1);

        // Push-only (n = 0, e.g. peer semaphore) advances push_cursor without touching slot_cursor
        let a_push = prepare_batch_ex(&mut st, 1, 32, 0, 0, 0, false, 1024, 256, false);
        assert_eq!(a_push.slot_base, 0);
        assert_eq!(a_push.push_slot, 32);
        assert_eq!(a_push.wait_tag, 0);
        let c_push = commit_batch_ex(&mut st, a_push.slot_base, a_push.push_slot, 0, 33, &[], 1024, 256, false);
        assert_eq!(c_push.new_slot_cursor, 0);
        assert_eq!(c_push.new_push_cursor, 33);
        assert_eq!(st.push_tag[32], 33);
        assert_eq!(st.slot_tag[0], 1); // untouched!

        // Push cursor wraparound at 256
        st.push_cursor = 255;
        let a255 = prepare_batch_ex(&mut st, 1, 33, 0, 0, 0, false, 1024, 256, false);
        assert_eq!(a255.push_slot, 255);
        let c255 = commit_batch_ex(&mut st, a255.slot_base, a255.push_slot, 0, 34, &[], 1024, 256, false);
        assert_eq!(c255.new_push_cursor, 0);
        // Next push_slot = 0 has wait_tag = 1 from batch 0!
        let a256 = prepare_batch_ex(&mut st, 1, 34, 0, 0, 0, false, 1024, 256, false);
        assert_eq!(a256.push_slot, 0);
        assert_eq!(a256.wait_tag, 1);
    }

    #[test]
    fn ext_ring_slot_tail_wrap_and_tag_max_across_1024() {
        let mut st = UmRingState::default();
        st.ring_epoch = 5;
        st.slot_cursor = 1010;
        st.push_cursor = 200;
        st.slot_tag[0] = 40;
        st.slot_tag[15] = 45;
        st.push_tag[200] = 42;

        // 1010 + 20 = 1030 > 1024 -> wraps slot_base to 0, wait_tag = max(42, 40, 45) = 45
        let a = prepare_batch_ex(&mut st, 5, 50, 123, 456, 20, false, 1024, 256, false);
        assert_eq!(a.slot_base, 0);
        assert_eq!(a.push_slot, 200);
        assert_eq!(a.wait_tag, 45);
        assert_eq!(st.last_bt0, 0);
        assert_eq!(st.last_bt1, 0);
    }

    #[test]
    fn h2d_ring_plan_alloc_same_bank_and_reject() {
        let bank_sz = 1u32 << 20;
        let base = H2dRingAllocIn {
            cur_bank: 0,
            cur_off: 64,
            bank_bytes: bank_sz,
            flags: GCL_H2D_RING_FLG_UM_READY | GCL_H2D_RING_FLG_HAS_SEM | GCL_H2D_RING_FLG_TRACK_BANK,
            req_bytes: 20, // aligns to 32
            ce2_tag: [10, 20],
            gr_tag: [30, 40],
            sem_cur: 5,
            pad: 0,
        };
        let o = h2d_ring_plan_alloc(&base);
        assert_eq!(o.ok, 1);
        assert_eq!(o.wrapped, 0);
        assert_eq!(o.bank, 0);
        assert_eq!(o.offset_in_bank, 64);
        assert_eq!(o.rel_offset, 64);
        assert_eq!(o.aligned_bytes, 32);
        assert_eq!(o.next_off, 96);
        assert_eq!(o.wait_ce2_tag, 0);
        assert_eq!(o.need_gr_sync, GCL_H2D_RING_SYNC_NONE);
        assert_eq!(o.clear_gr_tag, 0);
        assert_eq!(o.invalidate_l1_l2, 0);

        // Zero size or > bank_bytes or overflow rejected
        let mut bad = base;
        bad.req_bytes = 0;
        assert_eq!(h2d_ring_plan_alloc(&bad).ok, 0);
        bad.req_bytes = (bank_sz as u64) + 1;
        assert_eq!(h2d_ring_plan_alloc(&bad).ok, 0);
        bad.req_bytes = u64::MAX;
        assert_eq!(h2d_ring_plan_alloc(&bad).ok, 0);
        bad.req_bytes = 16;
        bad.bank_bytes = 0;
        assert_eq!(h2d_ring_plan_alloc(&bad).ok, 0);
    }

    #[test]
    fn h2d_ring_plan_alloc_wrap_ce2_and_gr_tags() {
        let bank_sz = 1u32 << 20;
        // Wrap from bank 0 -> bank 1 where bank 1 has pending CE2 tag and incomplete GR tag
        let inp = H2dRingAllocIn {
            cur_bank: 0,
            cur_off: bank_sz - 16,
            bank_bytes: bank_sz,
            flags: GCL_H2D_RING_FLG_UM_READY | GCL_H2D_RING_FLG_HAS_SEM | GCL_H2D_RING_FLG_TRACK_BANK,
            req_bytes: 17, // aligns to 32 -> overflows bank 0
            ce2_tag: [11, 22],
            gr_tag: [33, 44],
            sem_cur: 43, // < 44
            pad: 0,
        };
        let o = h2d_ring_plan_alloc(&inp);
        assert_eq!(o.ok, 1);
        assert_eq!(o.wrapped, 1);
        assert_eq!(o.bank, 1);
        assert_eq!(o.offset_in_bank, 0);
        assert_eq!(o.rel_offset, bank_sz);
        assert_eq!(o.aligned_bytes, 32);
        assert_eq!(o.next_off, 32);
        assert_eq!(o.wait_ce2_tag, 22);
        assert_eq!(o.need_gr_sync, GCL_H2D_RING_SYNC_GR_TAG);
        assert_eq!(o.clear_gr_tag, 1);
        assert_eq!(o.invalidate_l1_l2, 1);

        // When sem_cur >= gr_tag[1] (including signed wraparound), no GR sync needed, still clear tag
        let mut inp_done = inp;
        inp_done.gr_tag[1] = u32::MAX - 1;
        inp_done.sem_cur = 2; // 2 - (MAX-1) = +4 >= 0
        let o2 = h2d_ring_plan_alloc(&inp_done);
        assert_eq!(o2.wrapped, 1);
        assert_eq!(o2.need_gr_sync, GCL_H2D_RING_SYNC_NONE);
        assert_eq!(o2.clear_gr_tag, 1);

        // Untracked wrap (out_bank == NULL) with gr_tag == 0 requires UNTRACKED sync
        let mut inp_untracked = inp;
        inp_untracked.cur_bank = 1;
        inp_untracked.flags = GCL_H2D_RING_FLG_UM_READY; // no TRACK_BANK
        inp_untracked.gr_tag = [0, 0];
        inp_untracked.ce2_tag = [0, 0];
        let o3 = h2d_ring_plan_alloc(&inp_untracked);
        assert_eq!(o3.wrapped, 1);
        assert_eq!(o3.bank, 0);
        assert_eq!(o3.rel_offset, 0);
        assert_eq!(o3.wait_ce2_tag, 0);
        assert_eq!(o3.need_gr_sync, GCL_H2D_RING_SYNC_UNTRACKED);
        assert_eq!(o3.clear_gr_tag, 0);
        assert_eq!(o3.invalidate_l1_l2, 1);

        // Tracked wrap with gr_tag == 0 and !um_ready: no sync, no ce2 wait, no L1/L2 inv
        let mut inp_noum = inp;
        inp_noum.flags = GCL_H2D_RING_FLG_TRACK_BANK;
        inp_noum.gr_tag = [0, 0];
        let o4 = h2d_ring_plan_alloc(&inp_noum);
        assert_eq!(o4.wrapped, 1);
        assert_eq!(o4.wait_ce2_tag, 0);
        assert_eq!(o4.need_gr_sync, GCL_H2D_RING_SYNC_NONE);
        assert_eq!(o4.invalidate_l1_l2, 0);
    }

    #[test]
    fn w32_plan_append_budget_and_flush() {
        // Fits without flush
        let p0 = w32_plan_append(10, 4, 128);
        assert_eq!(p0.ok, 1);
        assert_eq!(p0.flush_before, 0);
        assert_eq!(p0.start_idx, 10);
        assert_eq!(p0.new_cnt, 14);
        assert_eq!(p0.flush_after, 0);

        // Exactly fills capacity -> flush_after = 1
        let p1 = w32_plan_append(120, 8, 128);
        assert_eq!(p1.ok, 1);
        assert_eq!(p1.flush_before, 0);
        assert_eq!(p1.start_idx, 120);
        assert_eq!(p1.new_cnt, 128);
        assert_eq!(p1.flush_after, 1);

        // Overflows current queue -> flush_before = 1, start_idx = 0
        let p2 = w32_plan_append(125, 4, 128);
        assert_eq!(p2.ok, 1);
        assert_eq!(p2.flush_before, 1);
        assert_eq!(p2.start_idx, 0);
        assert_eq!(p2.new_cnt, 4);
        assert_eq!(p2.flush_after, 0);

        // Full-capacity batch on non-empty queue -> both flush_before and flush_after
        let p3 = w32_plan_append(1, 128, 128);
        assert_eq!(p3.ok, 1);
        assert_eq!(p3.flush_before, 1);
        assert_eq!(p3.start_idx, 0);
        assert_eq!(p3.new_cnt, 128);
        assert_eq!(p3.flush_after, 1);

        // Invalid inputs rejected
        assert_eq!(w32_plan_append(0, 0, 128).ok, 0);
        assert_eq!(w32_plan_append(0, 129, 128).ok, 0);
        assert_eq!(w32_plan_append(0, 1, 0).ok, 0);
    }

    #[test]
    fn gpfifo_publish_pow2_wraparound_and_entry_parity() {
        let pb_va = 0x80_4040_0000u64 + 208u64 * 4096u64 + 3u64 * 256u64;
        let pb_words = 39u32;
        let expected_entry = crate::pushbuf::gpfifo_entry(pb_va, pb_words);

        for &gp_count in &[512u32, 1024u32, 2048u32, 4096u32] {
            let last = gp_count - 1;
            let o_wrap = plan_gpfifo_publish(&GpfifoPublishIn {
                pb_va,
                pb_words,
                gp_put: last,
                gp_count,
                pad: 0,
            });
            assert_eq!(o_wrap.ok, 1);
            assert_eq!(o_wrap.slot_idx, last);
            assert_eq!(o_wrap.next_gp_put, 0);
            assert_eq!(o_wrap.entry, expected_entry);

            let o_mid = plan_gpfifo_publish(&GpfifoPublishIn {
                pb_va,
                pb_words,
                gp_put: gp_count + 7,
                gp_count,
                pad: 0,
            });
            assert_eq!(o_mid.ok, 1);
            assert_eq!(o_mid.slot_idx, 7);
            assert_eq!(o_mid.next_gp_put, 8);
            assert_eq!(o_mid.entry, expected_entry);
        }

        // High-bit VA masking parity with pushbuf::gpfifo_entry
        let masked_va = 0xFFFF_FFFF_FFFF_FFFFu64;
        let o_mask = plan_gpfifo_publish(&GpfifoPublishIn {
            pb_va: masked_va,
            pb_words: 18,
            gp_put: u32::MAX,
            gp_count: 1024,
            pad: 0,
        });
        assert_eq!(o_mask.ok, 1);
        assert_eq!(o_mask.slot_idx, 1023);
        assert_eq!(o_mask.next_gp_put, 0);
        assert_eq!(o_mask.entry, crate::pushbuf::gpfifo_entry(masked_va, 18));
    }

    #[test]
    fn gpfifo_publish_rejects_zero_and_non_pow2() {
        for &bad_count in &[0u32, 3, 510, 513, 1000, 3000, u32::MAX] {
            let o = plan_gpfifo_publish(&GpfifoPublishIn {
                pb_va: 0x80_4040_0000,
                pb_words: 6,
                gp_put: 0,
                gp_count: bad_count,
                pad: 0,
            });
            assert_eq!(o.ok, 0);
            assert_eq!(o.entry, 0);
            assert_eq!(o.slot_idx, 0);
            assert_eq!(o.next_gp_put, 0);
        }
    }

    #[test]
    fn gpfifo_publish_ffi_null_safety_and_roundtrip() {
        use crate::ffi::gcl_cuda_rs_um_gpfifo_publish;
        use core::ptr;

        let valid_in = GpfifoPublishIn {
            pb_va: 0x80_404D_0000,
            pb_words: 12,
            gp_put: 511,
            gp_count: 512,
            pad: 0,
        };
        let mut out = GpfifoPublishOut::default();

        assert_eq!(gcl_cuda_rs_um_gpfifo_publish(ptr::null(), &mut out), 0);
        assert_eq!(gcl_cuda_rs_um_gpfifo_publish(&valid_in, ptr::null_mut()), 0);
        assert_eq!(gcl_cuda_rs_um_gpfifo_publish(ptr::null(), ptr::null_mut()), 0);

        let bad_in = GpfifoPublishIn {
            gp_count: 500,
            ..valid_in
        };
        assert_eq!(gcl_cuda_rs_um_gpfifo_publish(&bad_in, &mut out), 0);
        assert_eq!(out.ok, 0);

        assert_eq!(gcl_cuda_rs_um_gpfifo_publish(&valid_in, &mut out), 1);
        assert_eq!(out.ok, 1);
        assert_eq!(out.slot_idx, 511);
        assert_eq!(out.next_gp_put, 0);
        assert_eq!(out.entry, crate::pushbuf::gpfifo_entry(0x80_404D_0000, 12));
    }
}
