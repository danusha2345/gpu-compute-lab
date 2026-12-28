// SPDX-License-Identifier: GPL-2.0-only
//! Panic-free `no_std` UM/KM 32-word shared state codec and wrap-safe tag reconciliation.
//!
//! Mirrors the 32-word `umState[0..31]` shared-memory protocol at `KernelSemBuf + 0x100`
//! between `gcl_kmdf.sys` (`GclPublishUmState` / `GclSyncFromUmState`) and userspace
//! zero-syscall doorbell submission (`gcl_nvcuda.dll` / `gcl_cuda_rs`).

use crate::qmd_v3::gcl_rs_qmd_max_smem_for_boot0;

pub const GCL_UM_STATE_WORDS: usize = 32;
pub const GCL_UM_STATE_DEFAULT_COMPUTE_CLASS: u32 = 0xc7c0;
pub const GCL_UM_BLOCKED_TLB_DIRTY: u32 = 1;
pub const GCL_UM_BLOCKED_DATA_DIRTY: u32 = 2;

/// Input snapshot from `GCL_HW_CTX` used to pack `umState[0..31]`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclUmStatePackIn {
    pub local_mem_va: u64,
    pub local_mem_per_tpc: u64,
    pub copy_ext_va: u64,
    pub tex_pool_pa: u64,
    pub channel_state_lmem_va: u64,
    pub channel_state_lmem_tpc: u64,
    pub next_tag: u32,
    pub put: u32,
    pub last_window: u32,
    pub tlb_dirty: u32,
    pub data_dirty: u32,
    pub next_bank: u32,
    pub bank_tag_0: u32,
    pub bank_tag_1: u32,
    pub pending_tag: u32,
    pub cb3_bytes: u32,
    pub cb4_bytes: u32,
    pub ce_ready: u32,
    pub ce_disabled: u32,
    pub local_mem_per_thread: u32,
    pub ce2_pending_tag: u32,
    pub ce2_synced_on_gr_tag: u32,
    pub ce2_ready: u32,
    pub ce2_disabled: u32,
    pub ce2_runlist: u32,
    pub compute_class: u32,
    pub copy_code_ready: u32,
    pub copy_regs: u32,
    pub tex_pool_gen: u32,
    pub nvdec_ready: u32,
    pub nvdec_runlist: u32,
    pub nvdec_class: u32,
    pub nvdec_db: u32,
    pub nvenc_ready: u32,
    pub nvenc_runlist: u32,
    pub nvenc_class: u32,
    pub nvenc_db: u32,
    pub boot0: u32,
    pub channel_state_init: u32,
    pub channel_state_tex_gen: u32,
    pub last_release_wfi: u32,
    pub _pad: u32,
}

/// KM state reconciled in-place from `umState[0..31]`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclUmStateSync {
    pub next_tag: u32,
    pub put: u32,
    pub next_bank: u32,
    pub bank_tag_0: u32,
    pub bank_tag_1: u32,
    pub pending_tag: u32,
    pub ce2_synced_on_gr_tag: u32,
    pub data_dirty: u32,
    pub channel_state_valid: u32,
    pub last_release_wfi: u32,
    pub invalidate_caches: u32,
    pub _pad: u32,
}

/// Wrap-safe signed 32-bit sequence comparison (`(i32)(candidate - current) > 0`).
#[inline]
pub const fn tag_is_newer(candidate: u32, current: u32) -> bool {
    (candidate.wrapping_sub(current) as i32) > 0
}

/// Pure Rust packer for `umState[0..31]` (with `words[2] = 0` for KM ownership).
pub fn pack_um_state(input: &GclUmStatePackIn) -> [u32; GCL_UM_STATE_WORDS] {
    let blocked = (if input.tlb_dirty != 0 {
        GCL_UM_BLOCKED_TLB_DIRTY
    } else {
        0
    }) | (if input.data_dirty != 0 {
        GCL_UM_BLOCKED_DATA_DIRTY
    } else {
        0
    });

    let channel_state_ok = input.channel_state_init != 0
        && input.channel_state_lmem_va == input.local_mem_va
        && input.channel_state_lmem_tpc == input.local_mem_per_tpc
        && input.channel_state_tex_gen == input.tex_pool_gen;

    let mut w = [0u32; GCL_UM_STATE_WORDS];
    w[0] = input.next_tag;
    w[1] = input.put;
    w[2] = 0;
    w[3] = input.last_window;
    w[4] = blocked;
    w[5] = input.next_bank & 1;
    w[6] = input.bank_tag_0;
    w[7] = input.bank_tag_1;
    w[8] = input.pending_tag;
    w[9] = input.cb3_bytes;
    w[10] = input.cb4_bytes;
    w[11] = u32::from(input.ce_ready != 0 && input.ce_disabled == 0);
    w[12] = input.local_mem_va as u32;
    w[13] = (input.local_mem_va >> 32) as u32;
    w[14] = input.local_mem_per_tpc as u32;
    w[15] = (input.local_mem_per_tpc >> 32) as u32;
    w[16] = input.local_mem_per_thread;
    w[17] = input.ce2_pending_tag;
    w[18] = input.ce2_synced_on_gr_tag;
    w[19] = if input.ce2_ready != 0 && input.ce2_disabled == 0 {
        1 | (input.ce2_runlist << 8)
    } else {
        0
    };
    w[20] = if input.compute_class != 0 {
        input.compute_class
    } else {
        GCL_UM_STATE_DEFAULT_COMPUTE_CLASS
    };
    w[21] = if input.copy_code_ready != 0 {
        input.copy_regs
    } else {
        0
    };
    w[22] = input.copy_ext_va as u32;
    w[23] = (input.copy_ext_va >> 32) as u32;
    w[24] = if input.tex_pool_pa != 0 {
        1 | (input.tex_pool_gen << 1)
    } else {
        0
    };
    w[25] = if input.nvdec_ready != 0 {
        1 | ((input.nvdec_runlist & 0xff) << 8) | ((input.nvdec_class & 0xffff) << 16)
    } else {
        0
    };
    w[26] = input.nvdec_db;
    w[27] = if input.nvenc_ready != 0 {
        1 | ((input.nvenc_runlist & 0xff) << 8) | ((input.nvenc_class & 0xffff) << 16)
    } else {
        0
    };
    w[28] = input.nvenc_db;
    w[29] = gcl_rs_qmd_max_smem_for_boot0(input.boot0);
    w[30] = u32::from(channel_state_ok);
    w[31] = u32::from(input.last_release_wfi != 0);
    w
}

/// Pure Rust wrap-safe reconciliation of KM state from a 32-word `umState` snapshot.
/// Returns `true` if `words[2] == 1` (UM published new state that KM consumed),
/// or `false` if UM had not published (still propagates `data_dirty` from `words[4] & 2`).
pub fn reconcile_um_state(words: &[u32; GCL_UM_STATE_WORDS], km: &mut GclUmStateSync) -> bool {
    if (words[4] & GCL_UM_BLOCKED_DATA_DIRTY) != 0 {
        km.data_dirty = 1;
    }
    if words[2] != 1 {
        km.invalidate_caches = 0;
        return false;
    }

    let um_tag = words[0];
    let um_pend = words[8];
    let um_ce2_sync = words[18];

    if tag_is_newer(um_tag, km.next_tag) {
        km.next_tag = um_tag;
    }
    km.put = words[1] & 511;
    km.next_bank = words[5] & 1;
    km.bank_tag_0 = words[6];
    km.bank_tag_1 = words[7];
    if um_ce2_sync != 0
        && (km.ce2_synced_on_gr_tag == 0 || tag_is_newer(um_ce2_sync, km.ce2_synced_on_gr_tag))
    {
        km.ce2_synced_on_gr_tag = um_ce2_sync;
    }
    if um_pend != 0 && (km.pending_tag == 0 || tag_is_newer(um_pend, km.pending_tag)) {
        km.pending_tag = um_pend;
    }
    km.channel_state_valid = u32::from(words[30] == 1);
    km.last_release_wfi = u32::from(words[31] == 1);
    km.invalidate_caches = 1;
    true
}

/// FFI entry point: pack `GclUmStatePackIn` into 32 `u32` words.
/// Returns 1 on success, 0 on null/misaligned pointers.
///
/// # Safety
/// `input` must point to a valid aligned `GclUmStatePackIn`, and `out_words` must point
/// to at least 32 writable, 4-byte-aligned `u32` elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_um_state_pack(
    input: *const GclUmStatePackIn,
    out_words: *mut u32,
) -> u32 {
    if input.is_null() || out_words.is_null() || !input.is_aligned() || !out_words.is_aligned() {
        return 0;
    }
    // SAFETY: Caller guarantees valid aligned pointers and 32-word output capacity.
    let packed = pack_um_state(unsafe { &*input });
    unsafe {
        core::ptr::copy_nonoverlapping(packed.as_ptr(), out_words, GCL_UM_STATE_WORDS);
    }
    1
}

/// FFI entry point: reconcile 32-word `umState` snapshot into KM state `km`.
/// Returns 1 if UM had published (`words[2] == 1`) and KM state was updated,
/// 0 if `words[2] != 1` (or pointers invalid; `data_dirty` is still updated on valid pointers).
///
/// # Safety
/// `words` must point to 32 readable, 4-byte-aligned `u32` elements, and `km` must point
/// to a valid aligned `GclUmStateSync`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_um_state_reconcile(
    words: *const u32,
    km: *mut GclUmStateSync,
) -> u32 {
    if words.is_null() || km.is_null() || !words.is_aligned() || !km.is_aligned() {
        return 0;
    }
    // SAFETY: Caller guarantees 32-word readable buffer and valid aligned `GclUmStateSync`.
    let snap = unsafe { &*(words as *const [u32; GCL_UM_STATE_WORDS]) };
    let state = unsafe { &mut *km };
    u32::from(reconcile_um_state(snap, state))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn struct_abi_sizes() {
        assert_eq!(core::mem::size_of::<GclUmStatePackIn>(), 192);
        assert_eq!(core::mem::size_of::<GclUmStateSync>(), 48);
    }

    #[test]
    fn pack_all_32_words() {
        let inp = GclUmStatePackIn {
            local_mem_va: 0x0000_0080_4040_0000,
            local_mem_per_tpc: 0x0000_0001_0002_0000,
            copy_ext_va: 0x0000_00bf_8043_0000,
            tex_pool_pa: 0x1_2000_0000,
            channel_state_lmem_va: 0x0000_0080_4040_0000,
            channel_state_lmem_tpc: 0x0000_0001_0002_0000,
            next_tag: 42,
            put: 17,
            last_window: 0x1234,
            tlb_dirty: 1,
            data_dirty: 1,
            next_bank: 3,
            bank_tag_0: 40,
            bank_tag_1: 41,
            pending_tag: 42,
            cb3_bytes: 1024,
            cb4_bytes: 2048,
            ce_ready: 1,
            ce_disabled: 0,
            local_mem_per_thread: 4096,
            ce2_pending_tag: 9,
            ce2_synced_on_gr_tag: 8,
            ce2_ready: 1,
            ce2_disabled: 0,
            ce2_runlist: 2,
            compute_class: 0xc9c0,
            copy_code_ready: 1,
            copy_regs: 32,
            tex_pool_gen: 5,
            nvdec_ready: 1,
            nvdec_runlist: 3,
            nvdec_class: 0xc7b0,
            nvdec_db: 0x20,
            nvenc_ready: 1,
            nvenc_runlist: 4,
            nvenc_class: 0xc7b7,
            nvenc_db: 0x24,
            boot0: 0x1920_00a1, // AD102
            channel_state_init: 1,
            channel_state_tex_gen: 5,
            last_release_wfi: 1,
            _pad: 0,
        };
        let w = pack_um_state(&inp);
        assert_eq!(w[0], 42);
        assert_eq!(w[1], 17);
        assert_eq!(w[2], 0);
        assert_eq!(w[3], 0x1234);
        assert_eq!(w[4], 3);
        assert_eq!(w[5], 1);
        assert_eq!(w[6], 40);
        assert_eq!(w[7], 41);
        assert_eq!(w[8], 42);
        assert_eq!(w[9], 1024);
        assert_eq!(w[10], 2048);
        assert_eq!(w[11], 1);
        assert_eq!(w[12], 0x4040_0000);
        assert_eq!(w[13], 0x0000_0080);
        assert_eq!(w[14], 0x0002_0000);
        assert_eq!(w[15], 0x0000_0001);
        assert_eq!(w[16], 4096);
        assert_eq!(w[17], 9);
        assert_eq!(w[18], 8);
        assert_eq!(w[19], 1 | (2 << 8));
        assert_eq!(w[20], 0xc9c0);
        assert_eq!(w[21], 32);
        assert_eq!(w[22], 0x8043_0000);
        assert_eq!(w[23], 0x0000_00bf);
        assert_eq!(w[24], 1 | (5 << 1));
        assert_eq!(w[25], 1 | (3 << 8) | (0xc7b0 << 16));
        assert_eq!(w[26], 0x20);
        assert_eq!(w[27], 1 | (4 << 8) | (0xc7b7 << 16));
        assert_eq!(w[28], 0x24);
        assert_eq!(w[29], gcl_rs_qmd_max_smem_for_boot0(0x1920_00a1));
        assert_eq!(w[30], 1);
        assert_eq!(w[31], 1);
    }

    #[test]
    fn pack_defaults_and_disabled_flags() {
        let inp = GclUmStatePackIn {
            ce_ready: 1,
            ce_disabled: 1,
            ce2_ready: 1,
            ce2_disabled: 1,
            compute_class: 0,
            channel_state_init: 1,
            channel_state_lmem_va: 0x1000,
            local_mem_va: 0x2000,
            ..GclUmStatePackIn::default()
        };
        let w = pack_um_state(&inp);
        assert_eq!(w[11], 0);
        assert_eq!(w[19], 0);
        assert_eq!(w[20], GCL_UM_STATE_DEFAULT_COMPUTE_CLASS);
        assert_eq!(w[30], 0);
        assert_eq!(w[31], 0);
    }

    #[test]
    fn reconcile_u32_wraparound_tags() {
        // KM is near u32::MAX; UM wraps past 0 into small positive tags.
        let mut km = GclUmStateSync {
            next_tag: 0xffff_fffe,
            put: 10,
            next_bank: 0,
            bank_tag_0: 0xffff_fffd,
            bank_tag_1: 0xffff_fffe,
            pending_tag: 0xffff_fffc,
            ce2_synced_on_gr_tag: 0xffff_fffe,
            data_dirty: 0,
            channel_state_valid: 0,
            last_release_wfi: 0,
            invalidate_caches: 0,
            _pad: 0,
        };
        let mut words = [0u32; GCL_UM_STATE_WORDS];
        words[0] = 5; // wrapped past 0xffff_fffe
        words[1] = 515; // masks to 3
        words[2] = 1; // UM published
        words[4] = GCL_UM_BLOCKED_DATA_DIRTY;
        words[5] = 3; // masks to 1
        words[6] = 4;
        words[7] = 5;
        words[8] = 5; // wrapped pending_tag
        words[18] = 2; // wrapped ce2_synced_on_gr_tag
        words[30] = 1;
        words[31] = 1;

        assert!(reconcile_um_state(&words, &mut km));
        assert_eq!(km.next_tag, 5);
        assert_eq!(km.put, 3);
        assert_eq!(km.next_bank, 1);
        assert_eq!(km.bank_tag_0, 4);
        assert_eq!(km.bank_tag_1, 5);
        assert_eq!(km.pending_tag, 5);
        assert_eq!(km.ce2_synced_on_gr_tag, 2);
        assert_eq!(km.data_dirty, 1);
        assert_eq!(km.channel_state_valid, 1);
        assert_eq!(km.last_release_wfi, 1);
        assert_eq!(km.invalidate_caches, 1);

        // Stale UM tags (older across wrap boundary) must NOT regress KM tags.
        words[0] = 0xffff_ffff;
        words[8] = 0xffff_fffe;
        words[18] = 0xffff_ffff;
        words[30] = 0;
        words[31] = 0;
        assert!(reconcile_um_state(&words, &mut km));
        assert_eq!(km.next_tag, 5);
        assert_eq!(km.pending_tag, 5);
        assert_eq!(km.ce2_synced_on_gr_tag, 2);
        assert_eq!(km.channel_state_valid, 0);
        assert_eq!(km.last_release_wfi, 0);
    }

    #[test]
    fn reconcile_when_um_not_published_still_propagates_data_dirty() {
        let mut km = GclUmStateSync {
            next_tag: 100,
            put: 7,
            data_dirty: 0,
            ..GclUmStateSync::default()
        };
        let mut words = [0u32; GCL_UM_STATE_WORDS];
        words[0] = 200;
        words[1] = 99;
        words[2] = 0; // KM still owns
        words[4] = GCL_UM_BLOCKED_DATA_DIRTY;

        assert!(!reconcile_um_state(&words, &mut km));
        assert_eq!(km.data_dirty, 1);
        assert_eq!(km.next_tag, 100);
        assert_eq!(km.put, 7);
        assert_eq!(km.invalidate_caches, 0);
    }

    #[test]
    fn ffi_roundtrip_and_null_safety() {
        let inp = GclUmStatePackIn {
            next_tag: 77,
            put: 12,
            boot0: 0x1720_00a1,
            ..GclUmStatePackIn::default()
        };
        let mut buf = [0u32; GCL_UM_STATE_WORDS];
        assert_eq!(unsafe { gcl_rs_um_state_pack(core::ptr::null(), buf.as_mut_ptr()) }, 0);
        assert_eq!(unsafe { gcl_rs_um_state_pack(&inp, core::ptr::null_mut()) }, 0);
        assert_eq!(unsafe { gcl_rs_um_state_pack(&inp, buf.as_mut_ptr()) }, 1);
        assert_eq!(buf[0], 77);
        assert_eq!(buf[1], 12);

        buf[2] = 1;
        buf[0] = 88;
        let mut km = GclUmStateSync {
            next_tag: 77,
            ..GclUmStateSync::default()
        };
        assert_eq!(unsafe { gcl_rs_um_state_reconcile(core::ptr::null(), &mut km) }, 0);
        assert_eq!(unsafe { gcl_rs_um_state_reconcile(buf.as_ptr(), core::ptr::null_mut()) }, 0);
        assert_eq!(unsafe { gcl_rs_um_state_reconcile(buf.as_ptr(), &mut km) }, 1);
        assert_eq!(km.next_tag, 88);
    }
}
