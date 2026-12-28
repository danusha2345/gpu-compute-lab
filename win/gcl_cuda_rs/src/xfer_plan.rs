//! Pure `no_std` transfer routing planner for H2D/D2H sync, H2D/D2H async, and Peer P2P copies.
//!
//! Mirrors `win/gcl_kmdf/gcl_nvcuda.c` transfer routing:
//! - H2D sync: L2446-2784
//! - D2H sync: L2796-2908
//! - H2D async: L3519-3681
//! - D2H async: L3692-3746
//! - Peer / P2P leg: L2952-2979 and L3056-3200

use crate::mem_ops::compute_align16_window;

pub const XFER_H2D_RING_BANK_DEFAULT: u64 = 1 << 20;
pub const XFER_D2H_STG_BYTES_DEFAULT: u64 = 2 << 20;
pub const XFER_D2H_UM_MAX_BYTES: u64 = 2 << 20;
pub const XFER_PEER_UM_GR_MAX_BYTES: u64 = 256 << 10;
pub const XFER_P2P_CHUNK_DEFAULT: u64 = 8 << 20;
pub const XFER_BAR1_MIN_BYTES: u64 = 4 << 20;
pub const XFER_PEER_BAR1_MAX_ALLOC: u64 = 80 << 20;
pub const CUDA_SUCCESS: i32 = 0;
pub const CUDA_ERROR_INVALID_VALUE: i32 = 1;

// GCL6_VRAM_XFER opcodes
pub const XFER_OP_STAGE_D2H: u32 = 2;
pub const XFER_OP_STAGE_H2D: u32 = 3;
pub const XFER_OP_UVA_D2H: u32 = 5;
pub const XFER_OP_UVA_H2D: u32 = 6;
pub const XFER_OP_CE2_H2D: u32 = 7;
pub const XFER_OP_CE2_D2H: u32 = 8;
pub const XFER_OP_BYTE_CE: u32 = 9;

// H2D sync routes
pub const H2D_ROUTE_NOOP: u32 = 0;
pub const H2D_ROUTE_W32: u32 = 1;
pub const H2D_ROUTE_CE2_NB: u32 = 2;
pub const H2D_ROUTE_UVA: u32 = 3;
pub const H2D_ROUTE_RING_PP: u32 = 4;
pub const H2D_ROUTE_RING_SINGLE: u32 = 5;
pub const H2D_ROUTE_STAGE_MDL: u32 = 6;

// H2dPlanIn::flags bits
pub const H2D_FLG_IN_W32_FB: u32 = 1 << 0;
pub const H2D_FLG_UM_READY: u32 = 1 << 1;
pub const H2D_FLG_PUSH_VA: u32 = 1 << 2;
pub const H2D_FLG_W32_ON: u32 = 1 << 3;
pub const H2D_FLG_CE2_LIVE: u32 = 1 << 4;
pub const H2D_FLG_HW_PENDING: u32 = 1 << 5;
pub const H2D_FLG_GR_ALL_NB: u32 = 1 << 6;
pub const H2D_FLG_STICKY_ERR: u32 = 1 << 7;

// H2dPlanOut::rmw_flags bits
pub const H2D_RMW_HEAD: u32 = 1 << 0;
pub const H2D_RMW_TAIL: u32 = 1 << 1;
pub const H2D_RMW_STACK_PAD: u32 = 1 << 2;
pub const H2D_RMW_HEAP_PAD: u32 = 1 << 3;
pub const H2D_RMW_NEED_RING_ENSURE: u32 = 1 << 4;

// D2H sync routes
pub const D2H_ROUTE_NOOP: u32 = 0;
pub const D2H_ROUTE_UVA: u32 = 1;
pub const D2H_ROUTE_STG: u32 = 2;
pub const D2H_ROUTE_STAGE_MDL: u32 = 3;
pub const D2H_ROUTE_UM_UVA: u32 = 4;
pub const D2H_ROUTE_UM_STG: u32 = 5;

// D2hPlanIn::um_flags bits
pub const D2H_FLG_UM_GR_COPY: u32 = 1 << 0;
pub const D2H_FLG_BUF_VA_ALIGN16: u32 = 1 << 1;
pub const D2H_FLG_SRC_VA_ALIGN16: u32 = 1 << 2;

// D2hPlanOut::pad_mode values
pub const D2H_PAD_NONE: u32 = 0;
pub const D2H_PAD_STACK_4K: u32 = 1;
pub const D2H_PAD_HEAP: u32 = 2;

// H2D async routes
pub const H2DA_ROUTE_SYNC_FALLBACK: u32 = 0;
pub const H2DA_ROUTE_W32: u32 = 1;
pub const H2DA_ROUTE_CE2_UVA: u32 = 2;
pub const H2DA_ROUTE_RING_CE2: u32 = 3;
pub const H2DA_ROUTE_RING_BATCH: u32 = 4;

// H2dAsyncPlanIn::flags bits
pub const H2DA_FLG_W32_ON: u32 = 1 << 0;
pub const H2DA_FLG_UM_READY: u32 = 1 << 1;
pub const H2DA_FLG_PUSH_VA: u32 = 1 << 2;
pub const H2DA_FLG_CE2_LIVE: u32 = 1 << 3;
pub const H2DA_FLG_HW_PENDING: u32 = 1 << 4;
pub const H2DA_FLG_INDEPENDENT: u32 = 1 << 5;
pub const H2DA_FLG_STREAM_GR_DONE: u32 = 1 << 6;
pub const H2DA_FLG_GR_MULTI_STREAM: u32 = 1 << 7;
pub const H2DA_FLG_GR_ALL_NB: u32 = 1 << 8;

// D2H async routes
pub const D2HA_ROUTE_SYNC_FALLBACK: u32 = 0;
pub const D2HA_ROUTE_CE2_UVA: u32 = 1;
pub const D2HA_ROUTE_BATCH_D2D: u32 = 2;

// Peer routes
pub const PEER_ROUTE_BAR1_DIRECT: u32 = 1;
pub const PEER_ROUTE_BAR1_SLIDE: u32 = 2;
pub const PEER_ROUTE_STAGED_UVA: u32 = 3;
pub const PEER_ROUTE_STAGED_HOST: u32 = 4;

// PeerPlanIn::flags bits
pub const PEER_FLG_ACTIVE: u32 = 1 << 0;
pub const PEER_FLG_GRAPH_COPY: u32 = 1 << 1;
pub const PEER_FLG_DST_NE_CUR: u32 = 1 << 2;
pub const PEER_FLG_VA_LOCKED: u32 = 1 << 3;
pub const PEER_FLG_NO_BAR1: u32 = 1 << 4;
pub const PEER_FLG_SRC_UVA0: u32 = 1 << 5;
pub const PEER_FLG_DST_UVA0: u32 = 1 << 6;
pub const PEER_FLG_SRC_UVA1: u32 = 1 << 7;
pub const PEER_FLG_DST_UVA1: u32 = 1 << 8;
pub const PEER_FLG_PREFER_CE2_PUSH: u32 = 1 << 9;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclRsPeerCapsIn {
    pub src_dev: i32,
    pub dst_dev: i32,
    pub dst_bar1_pa: u64,
    pub dst_bar1_mapped_base: u64,
    pub dst_bar1_mapped_bytes: u64,
    pub env_override: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct H2dPlanIn {
    pub dst_va: u64,
    pub off: u64,
    pub buf_len: u64,
    pub src_host_ptr: u64,
    pub byte_count: u64,
    pub uva_in: u64,
    pub unpin_cap: u64,
    pub flags: u32,
    pub nb_graph_tag: u32,
    pub ring_bank_bytes: u32,
    pub pad: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct H2dPlanOut {
    pub route: u32,
    pub use_uva: u32,
    pub rmw_flags: u32,
    pub pad: u32,
    pub xoff: u64,
    pub send_len: u64,
    pub lead: u64,
    pub tail_rem: u64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct D2hPlanIn {
    pub off: u64,
    pub buf_len: u64,
    pub dst_host_ptr: u64,
    pub byte_count: u64,
    pub uva_in: u64,
    pub unpin_cap: u64,
    pub ce2_live: u32,
    pub sticky_err: u32,
    pub um_flags: u32,
    pub pad: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct D2hPlanOut {
    pub route: u32,
    pub pad_mode: u32,
    pub lead: u32,
    pub pad_delta: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct H2dAsyncPlanIn {
    pub dst_va: u64,
    pub src_host_ptr: u64,
    pub byte_count: u64,
    pub uva_in: u64,
    pub stream_id: u64,
    pub last_gr_stream: u64,
    pub flags: u32,
    pub ring_bank_bytes: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct H2dAsyncPlanOut {
    pub route: u32,
    pub need_gr_sync: u32,
    pub tail_w32_cnt: u32,
    pub can_fallback_batch: u32,
    pub n16: u64,
    pub tail_rem: u64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct D2hAsyncPlanIn {
    pub dst_host_ptr: u64,
    pub src_va: u64,
    pub byte_count: u64,
    pub has_uva: u32,
    pub ce2_live: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct D2hAsyncPlanOut {
    pub route: u32,
    pub can_fallback_batch: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PeerPlanIn {
    pub dst_vram_pa: u64,
    pub dst_off: u64,
    pub byte_count: u64,
    pub dst_bar1_pa: u64,
    pub dst_bar1_mapped_base: u64,
    pub dst_bar1_mapped_bytes: u64,
    pub flags: u32,
    pub peer_imported_count: u32,
    pub default_chunk: u64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PeerPlanOut {
    pub route: u32,
    pub skip_dst_sync: u32,
    pub need_bar1_slide: u32,
    pub use_uva: u32,
    pub single_shot: u32,
    pub chunk_bytes: u32,
    pub bar1_off: u64,
}

const _: () = {
    assert!(core::mem::size_of::<H2dPlanIn>() == 72);
    assert!(core::mem::size_of::<H2dPlanOut>() == 48);
    assert!(core::mem::size_of::<D2hPlanIn>() == 64);
    assert!(core::mem::size_of::<D2hPlanOut>() == 16);
    assert!(core::mem::size_of::<H2dAsyncPlanIn>() == 56);
    assert!(core::mem::size_of::<H2dAsyncPlanOut>() == 32);
    assert!(core::mem::size_of::<D2hAsyncPlanIn>() == 32);
    assert!(core::mem::size_of::<D2hAsyncPlanOut>() == 8);
    assert!(core::mem::size_of::<GclRsPeerCapsIn>() == 40);
    assert!(core::mem::align_of::<GclRsPeerCapsIn>() == 8);
    assert!(core::mem::offset_of!(GclRsPeerCapsIn, src_dev) == 0);
    assert!(core::mem::offset_of!(GclRsPeerCapsIn, dst_dev) == 4);
    assert!(core::mem::offset_of!(GclRsPeerCapsIn, dst_bar1_pa) == 8);
    assert!(core::mem::offset_of!(GclRsPeerCapsIn, dst_bar1_mapped_base) == 16);
    assert!(core::mem::offset_of!(GclRsPeerCapsIn, dst_bar1_mapped_bytes) == 24);
    assert!(core::mem::offset_of!(GclRsPeerCapsIn, env_override) == 32);
    assert!(core::mem::size_of::<PeerPlanIn>() == 64);
    assert!(core::mem::offset_of!(PeerPlanIn, dst_vram_pa) == 0);
    assert!(core::mem::offset_of!(PeerPlanIn, dst_off) == 8);
    assert!(core::mem::offset_of!(PeerPlanIn, byte_count) == 16);
    assert!(core::mem::offset_of!(PeerPlanIn, dst_bar1_pa) == 24);
    assert!(core::mem::offset_of!(PeerPlanIn, dst_bar1_mapped_base) == 32);
    assert!(core::mem::offset_of!(PeerPlanIn, dst_bar1_mapped_bytes) == 40);
    assert!(core::mem::offset_of!(PeerPlanIn, flags) == 48);
    assert!(core::mem::offset_of!(PeerPlanIn, peer_imported_count) == 52);
    assert!(core::mem::offset_of!(PeerPlanIn, default_chunk) == 56);
    assert!(core::mem::size_of::<PeerPlanOut>() == 32);
};

/// Plans synchronous H2D routing and MDL stage alignment/RMW parameters.
///
/// Mirrors `gcl_nvcuda.c` lines 2446-2784.
pub fn plan_h2d(inp: &H2dPlanIn) -> H2dPlanOut {
    let n = inp.byte_count;
    if n == 0 {
        return H2dPlanOut {
            route: H2D_ROUTE_NOOP,
            ..H2dPlanOut::default()
        };
    }

    let in_w32_fb = (inp.flags & H2D_FLG_IN_W32_FB) != 0;
    let um_ready = (inp.flags & H2D_FLG_UM_READY) != 0;
    let push_va = (inp.flags & H2D_FLG_PUSH_VA) != 0;
    let w32_on = (inp.flags & H2D_FLG_W32_ON) != 0;
    let ce2_live = (inp.flags & H2D_FLG_CE2_LIVE) != 0;
    let hw_pending = (inp.flags & H2D_FLG_HW_PENDING) != 0;
    let gr_all_nb = (inp.flags & H2D_FLG_GR_ALL_NB) != 0;
    let sticky_err = (inp.flags & H2D_FLG_STICKY_ERR) != 0;
    let ring_bank = if inp.ring_bank_bytes != 0 {
        inp.ring_bank_bytes as u64
    } else {
        XFER_H2D_RING_BANK_DEFAULT
    };

    if !in_w32_fb
        && (4..=256).contains(&n)
        && (n & 3) == 0
        && (inp.dst_va & 3) == 0
        && um_ready
        && push_va
        && w32_on
    {
        return H2dPlanOut {
            route: H2D_ROUTE_W32,
            ..H2dPlanOut::default()
        };
    }

    // Compute MDL stage fallback alignment window upfront so callers can always fall back cleanly.
    let mut mdl_xoff = inp.off;
    let mut mdl_send = n;
    let mut mdl_lead = 0u64;
    let mut mdl_tail_rem = 0u64;
    let mut mdl_rmw = 0u32;

    let needs_align = ((inp.off & 15) != 0)
        || ((inp.src_host_ptr & 15) != 0)
        || ((n & 15) != 0)
        || n < 16;
    if needs_align {
        let win = usize::try_from(n)
            .ok()
            .and_then(|n_us| compute_align16_window(inp.off, n_us, inp.buf_len));
        if let Some(w) = win {
            mdl_lead = w.lead as u64;
            mdl_xoff = w.aligned_off;
            mdl_send = w.padded_len as u64;
            let span = mdl_lead + n;
            if mdl_lead != 0 {
                mdl_rmw |= H2D_RMW_HEAD;
            }
            if mdl_send > span {
                mdl_rmw |= H2D_RMW_TAIL;
            }
            if mdl_send <= 4096 {
                mdl_rmw |= H2D_RMW_STACK_PAD;
            } else {
                mdl_rmw |= H2D_RMW_HEAP_PAD;
            }
        } else {
            let est = ((inp.off & 15).saturating_add(n).saturating_add(15)) & !15;
            if est >= 32 {
                let pref = n & !15;
                let mut rem = n - pref;
                let end_pref = inp.off.saturating_add(pref);
                if end_pref < inp.buf_len {
                    let avail = inp.buf_len - end_pref;
                    if rem > avail {
                        rem = avail;
                    }
                } else {
                    rem = 0;
                }
                if pref > 0 {
                    mdl_send = pref;
                    mdl_tail_rem = rem;
                    mdl_rmw |= H2D_RMW_HEAP_PAD;
                }
            }
        }
    }

    if n >= 16 && (((inp.off | n) & 15) == 0 || ce2_live) {
        let uva_ok = inp.uva_in != 0
            && (ce2_live || (inp.src_host_ptr & 15) == 0 || (inp.uva_in & 15) == 0);
        if !uva_ok && n <= inp.unpin_cap && !sticky_err {
            mdl_rmw |= H2D_RMW_NEED_RING_ENSURE;
        }
        if hw_pending
            && gr_all_nb
            && inp.nb_graph_tag != 0
            && ce2_live
            && (uva_ok || n <= ring_bank)
        {
            return H2dPlanOut {
                route: H2D_ROUTE_CE2_NB,
                use_uva: u32::from(uva_ok),
                rmw_flags: mdl_rmw,
                pad: 0,
                xoff: mdl_xoff,
                send_len: mdl_send,
                lead: mdl_lead,
                tail_rem: mdl_tail_rem,
            };
        }
        if uva_ok {
            return H2dPlanOut {
                route: H2D_ROUTE_UVA,
                use_uva: 1,
                rmw_flags: mdl_rmw,
                pad: 0,
                xoff: mdl_xoff,
                send_len: mdl_send,
                lead: mdl_lead,
                tail_rem: mdl_tail_rem,
            };
        }
        if n <= inp.unpin_cap && !sticky_err {
            let route = if ce2_live && n > ring_bank {
                H2D_ROUTE_RING_PP
            } else {
                H2D_ROUTE_RING_SINGLE
            };
            return H2dPlanOut {
                route,
                use_uva: 0,
                rmw_flags: mdl_rmw,
                pad: 0,
                xoff: mdl_xoff,
                send_len: mdl_send,
                lead: mdl_lead,
                tail_rem: mdl_tail_rem,
            };
        }
    }

    H2dPlanOut {
        route: H2D_ROUTE_STAGE_MDL,
        use_uva: 0,
        rmw_flags: mdl_rmw,
        pad: 0,
        xoff: mdl_xoff,
        send_len: mdl_send,
        lead: mdl_lead,
        tail_rem: mdl_tail_rem,
    }
}

/// Plans synchronous D2H routing and MDL stage alignment padding.
///
/// Mirrors `gcl_nvcuda.c` lines 2796-2908.
pub fn plan_d2h(inp: &D2hPlanIn) -> D2hPlanOut {
    let n = inp.byte_count;
    if n == 0 {
        return D2hPlanOut {
            route: D2H_ROUTE_NOOP,
            ..D2hPlanOut::default()
        };
    }

    let ce2_live = inp.ce2_live != 0;
    let sticky_err = inp.sticky_err != 0;

    // Precompute MDL stage pad parameters for fallback.
    let mut pad_mode = D2H_PAD_NONE;
    let mut lead = 0u32;
    let mut pad_delta = 0u32;
    let needs_align = ((inp.off & 15) != 0)
        || ((inp.dst_host_ptr & 15) != 0)
        || ((n & 15) != 0)
        || n < 16;
    if needs_align {
        if let Some(w) = usize::try_from(n)
            .ok()
            .and_then(|n_us| compute_align16_window(inp.off, n_us, inp.buf_len))
        {
            lead = w.lead as u32;
            pad_delta = (w.padded_len as u64).saturating_sub(n) as u32;
            pad_mode = if w.padded_len <= 4096 {
                D2H_PAD_STACK_4K
            } else {
                D2H_PAD_HEAP
            };
        }
    }

    let um_gr_copy = (inp.um_flags & D2H_FLG_UM_GR_COPY) != 0;
    let buf_va_a16 = (inp.um_flags & D2H_FLG_BUF_VA_ALIGN16) != 0;
    let src_va_a16 = (inp.um_flags & D2H_FLG_SRC_VA_ALIGN16) != 0;
    if um_gr_copy && !sticky_err && n <= XFER_D2H_UM_MAX_BYTES {
        if inp.uva_in != 0 && n >= 16 && src_va_a16 && ((inp.uva_in | n) & 15) == 0 {
            return D2hPlanOut {
                route: D2H_ROUTE_UM_UVA,
                pad_mode,
                lead,
                pad_delta,
            };
        }
        if buf_va_a16 {
            if n >= 16 && ((inp.off | n) & 15) == 0 && inp.off.checked_add(n).is_some_and(|e| e <= inp.buf_len) {
                return D2hPlanOut {
                    route: D2H_ROUTE_UM_STG,
                    pad_mode,
                    lead: 0,
                    pad_delta: 0,
                };
            }
            if pad_mode != D2H_PAD_NONE && n.saturating_add(pad_delta as u64) <= XFER_D2H_UM_MAX_BYTES {
                return D2hPlanOut {
                    route: D2H_ROUTE_UM_STG,
                    pad_mode,
                    lead,
                    pad_delta,
                };
            }
        }
    }

    if inp.uva_in != 0
        && (ce2_live
            || (n >= 16
                && (((inp.off | inp.dst_host_ptr | n) & 15) == 0
                    || ((inp.off | inp.uva_in | n) & 15) == 0)))
    {
        return D2hPlanOut {
            route: D2H_ROUTE_UVA,
            pad_mode,
            lead,
            pad_delta,
        };
    }

    if inp.uva_in == 0 && n >= 16 && n <= inp.unpin_cap && ((inp.off | n) & 15) == 0 && !sticky_err
    {
        return D2hPlanOut {
            route: D2H_ROUTE_STG,
            pad_mode,
            lead,
            pad_delta,
        };
    }

    D2hPlanOut {
        route: D2H_ROUTE_STAGE_MDL,
        pad_mode,
        lead,
        pad_delta,
    }
}

/// Plans asynchronous H2D routing (w32 / CE2 UVA / ring CE2 / ring batch / sync fallback).
///
/// Mirrors `gcl_nvcuda.c` lines 3519-3681.
pub fn plan_h2d_async(inp: &H2dAsyncPlanIn) -> H2dAsyncPlanOut {
    let n = inp.byte_count;
    let w32_on = (inp.flags & H2DA_FLG_W32_ON) != 0;
    let um_ready = (inp.flags & H2DA_FLG_UM_READY) != 0;
    let push_va = (inp.flags & H2DA_FLG_PUSH_VA) != 0;
    let ce2_live = (inp.flags & H2DA_FLG_CE2_LIVE) != 0;
    let hw_pending = (inp.flags & H2DA_FLG_HW_PENDING) != 0;
    let independent = (inp.flags & H2DA_FLG_INDEPENDENT) != 0;
    let stream_gr_done = (inp.flags & H2DA_FLG_STREAM_GR_DONE) != 0;
    let gr_multi_stream = (inp.flags & H2DA_FLG_GR_MULTI_STREAM) != 0;
    let gr_all_nb = (inp.flags & H2DA_FLG_GR_ALL_NB) != 0;
    let ring_bank = if inp.ring_bank_bytes != 0 {
        inp.ring_bank_bytes as u64
    } else {
        XFER_H2D_RING_BANK_DEFAULT
    };

    if (4..=256).contains(&n)
        && (n & 3) == 0
        && (inp.dst_va & 3) == 0
        && w32_on
        && um_ready
        && push_va
    {
        return H2dAsyncPlanOut {
            route: H2DA_ROUTE_W32,
            ..H2dAsyncPlanOut::default()
        };
    }

    if n >= 16 && (n / 16) <= u32::MAX as u64 {
        let aligned16 = ((inp.dst_va | n) & 15) == 0;
        let aligned4_d16 = (inp.dst_va & 15) == 0 && (n & 3) == 0;
        let uva_ok = inp.uva_in != 0 && (ce2_live || (inp.src_host_ptr & 15) == 0);
        let n16 = n & !15;
        let tail_rem = n - n16;
        let tail_w32_cnt = if tail_rem > 0 && (tail_rem & 3) == 0 && um_ready && push_va {
            (tail_rem / 4) as u32
        } else {
            0
        };
        let can_batch = aligned16 || aligned4_d16;

        if uva_ok && (n >= 65_536 || (!aligned16 && ce2_live)) {
            let ind = independent || stream_gr_done;
            let need_gr_sync = hw_pending
                && !ind
                && (gr_multi_stream
                    || inp.stream_id == 0
                    || inp.last_gr_stream == 0
                    || inp.last_gr_stream == inp.stream_id);
            return H2dAsyncPlanOut {
                route: H2DA_ROUTE_CE2_UVA,
                need_gr_sync: u32::from(need_gr_sync),
                tail_w32_cnt,
                can_fallback_batch: u32::from(can_batch && n <= ring_bank),
                n16,
                tail_rem,
            };
        }

        if (can_batch || ce2_live) && n <= ring_bank {
            let diff_stream = inp.last_gr_stream != 0
                && ((inp.stream_id == 0 && gr_all_nb)
                    || (inp.stream_id != 0 && inp.stream_id != inp.last_gr_stream));
            if hw_pending && ce2_live && diff_stream && (!gr_multi_stream || gr_all_nb) {
                return H2dAsyncPlanOut {
                    route: H2DA_ROUTE_RING_CE2,
                    need_gr_sync: 0,
                    tail_w32_cnt,
                    can_fallback_batch: u32::from(can_batch),
                    n16,
                    tail_rem,
                };
            }
            if can_batch {
                return H2dAsyncPlanOut {
                    route: H2DA_ROUTE_RING_BATCH,
                    need_gr_sync: 0,
                    tail_w32_cnt,
                    can_fallback_batch: 0,
                    n16,
                    tail_rem,
                };
            }
        }
    }

    H2dAsyncPlanOut {
        route: H2DA_ROUTE_SYNC_FALLBACK,
        ..H2dAsyncPlanOut::default()
    }
}

/// Plans asynchronous D2H routing (CE2 UVA / batch D2D / sync fallback).
///
/// Mirrors `gcl_nvcuda.c` lines 3692-3746.
pub fn plan_d2h_async(inp: &D2hAsyncPlanIn) -> D2hAsyncPlanOut {
    let n = inp.byte_count;
    let ce2_live = inp.ce2_live != 0;
    if n >= 16 && (n / 16) <= u32::MAX as u64 {
        let aligned16 = ((inp.dst_host_ptr | inp.src_va | n) & 15) == 0;
        let uva_ok = inp.has_uva != 0 && (aligned16 || ce2_live);
        if uva_ok {
            if n > XFER_D2H_UM_MAX_BYTES || (!aligned16 && ce2_live) {
                return D2hAsyncPlanOut {
                    route: D2HA_ROUTE_CE2_UVA,
                    can_fallback_batch: u32::from(aligned16),
                };
            }
            if aligned16 {
                return D2hAsyncPlanOut {
                    route: D2HA_ROUTE_BATCH_D2D,
                    can_fallback_batch: 0,
                };
            }
        }
    }

    D2hAsyncPlanOut {
        route: D2HA_ROUTE_SYNC_FALLBACK,
        can_fallback_batch: 0,
    }
}

/// Plans cross-device Peer P2P routing (direct BAR1 / BAR1 slide / staged UVA / staged host).
///
/// Mirrors `gcl_nvcuda.c` lines 3056-3200.
pub fn plan_peer(inp: &PeerPlanIn) -> PeerPlanOut {
    let peer_active = (inp.flags & PEER_FLG_ACTIVE) != 0;
    let graph_copy = (inp.flags & PEER_FLG_GRAPH_COPY) != 0;
    let dst_ne_cur = (inp.flags & PEER_FLG_DST_NE_CUR) != 0;
    let va_locked = (inp.flags & PEER_FLG_VA_LOCKED) != 0 || inp.peer_imported_count > 0;
    let no_bar1 = (inp.flags & PEER_FLG_NO_BAR1) != 0;
    let has_s0 = (inp.flags & PEER_FLG_SRC_UVA0) != 0;
    let has_d0 = (inp.flags & PEER_FLG_DST_UVA0) != 0;
    let has_s1 = (inp.flags & PEER_FLG_SRC_UVA1) != 0;
    let has_d1 = (inp.flags & PEER_FLG_DST_UVA1) != 0;
    let prefer_ce2_push = (inp.flags & PEER_FLG_PREFER_CE2_PUSH) != 0;

    let skip_dst_sync = u32::from(peer_active && graph_copy && dst_ne_cur);
    let n = inp.byte_count;

    // Staged P2P chunk size and UVA decision (always computed for fallback or direct use).
    let def_chunk = if inp.default_chunk != 0 {
        inp.default_chunk
    } else {
        XFER_P2P_CHUNK_DEFAULT
    };
    let chunk: u64 = if has_s0 && has_d0 && has_s1 && has_d1 {
        if n <= (1792 << 10) {
            2 << 20
        } else if n <= (12 << 20) {
            1 << 20
        } else if n <= (24 << 20) {
            2 << 20
        } else {
            4 << 20
        }
    } else {
        def_chunk
    };
    let use_uva = (has_s0 && has_d0) && (n <= chunk || (has_s1 && has_d1));
    let bar1_eligible = !no_bar1
        && inp.dst_bar1_pa != 0
        && inp.dst_bar1_mapped_bytes >= XFER_BAR1_MIN_BYTES
        && inp.dst_vram_pa != 0;
    let single_shot = n <= chunk || (prefer_ce2_push && bar1_eligible && n <= inp.dst_bar1_mapped_bytes);
    let chunk_bytes = if chunk > u32::MAX as u64 {
        u32::MAX
    } else {
        chunk as u32
    };

    if bar1_eligible {
        if let Some(dst_pa) = inp.dst_vram_pa.checked_add(inp.dst_off) {
            let in_window = dst_pa >= inp.dst_bar1_mapped_base
                && (dst_pa - inp.dst_bar1_mapped_base)
                    .checked_add(n)
                    .is_some_and(|end| end <= inp.dst_bar1_mapped_bytes);
            if in_window {
                return PeerPlanOut {
                    route: PEER_ROUTE_BAR1_DIRECT,
                    skip_dst_sync,
                    need_bar1_slide: 0,
                    use_uva: u32::from(use_uva),
                    single_shot: u32::from(single_shot),
                    chunk_bytes,
                    bar1_off: dst_pa - inp.dst_bar1_mapped_base,
                };
            }
            if !va_locked && n <= inp.dst_bar1_mapped_bytes {
                return PeerPlanOut {
                    route: PEER_ROUTE_BAR1_SLIDE,
                    skip_dst_sync,
                    need_bar1_slide: 1,
                    use_uva: u32::from(use_uva),
                    single_shot: u32::from(single_shot),
                    chunk_bytes,
                    bar1_off: 0,
                };
            }
        }
    }

    PeerPlanOut {
        route: if use_uva {
            PEER_ROUTE_STAGED_UVA
        } else {
            PEER_ROUTE_STAGED_HOST
        },
        skip_dst_sync,
        need_bar1_slide: 0,
        use_uva: u32::from(use_uva),
        single_shot: u32::from(single_shot),
        chunk_bytes,
        bar1_off: 0,
    }
}


/// Default Direct BAR1 P2P enablement check (cuDeviceCanAccessPeer).
#[inline]
pub const fn peer_can_access(inp: &GclRsPeerCapsIn) -> bool {
    if inp.env_override == 0 {
        return false;
    }
    if inp.src_dev < 0 || inp.dst_dev < 0 || inp.src_dev == inp.dst_dev {
        return false;
    }
    inp.dst_bar1_pa != 0 && inp.dst_bar1_mapped_bytes >= XFER_BAR1_MIN_BYTES
}

/// Evaluates cuDeviceGetP2PAttribute (ttrib 1..=4).
#[inline]
pub const fn peer_get_attribute(inp: &GclRsPeerCapsIn, attrib: i32) -> Result<i32, i32> {
    if inp.src_dev < 0 || inp.dst_dev < 0 {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }
    if inp.src_dev == inp.dst_dev {
        return Ok(0);
    }
    match attrib {
        1 => Ok(1),
        2 => Ok(if peer_can_access(inp) { 1 } else { 0 }),
        3 => Ok(0),
        4 => Ok(0),
        _ => Err(CUDA_ERROR_INVALID_VALUE),
    }
}

/// Validates BAR1 remote VRAM VA import bounds and GCL_VA_PARTITIONS slot aliasing (src_slot != dst_slot).
#[inline]
pub const fn peer_import_offset(
    vram_pa: u64,
    len: u64,
    bar1_pa: u64,
    bar1_mapped_base: u64,
    bar1_mapped_bytes: u64,
    src_slot: u32,
    dst_slot: u32,
) -> Option<u64> {
    if src_slot == dst_slot {
        return None;
    }
    if vram_pa == 0 || len == 0 || bar1_pa == 0 || bar1_mapped_bytes < XFER_BAR1_MIN_BYTES {
        return None;
    }
    if vram_pa < bar1_mapped_base {
        return None;
    }
    let off = vram_pa - bar1_mapped_base;
    let Some(end) = off.checked_add(len) else {
        return None;
    };
    if end > bar1_mapped_bytes {
        return None;
    }
    bar1_pa.checked_add(off)
}

/// Computes the PreferBar1 boolean hint (  or 1) for cuMemAlloc_v2 without duplicate
/// user-mode byte accounting (KMD VramSpans remains the single source of truth).
#[inline]
pub const fn alloc_prefer_bar1(
    bytesize: u64,
    ndevs: i32,
    peer_enabled_mask: u64,
    peer_prefer_bar1: i32,
    bar1_mapped_bytes: u64,
    vram_bytes: u64,
) -> u64 {
    if bytesize == 0 || ndevs < 2 {
        return 0;
    }
    if bar1_mapped_bytes > 0 && bar1_mapped_bytes < XFER_BAR1_MIN_BYTES {
        return 0;
    }
    if peer_enabled_mask == 0 && peer_prefer_bar1 == 0 {
        return 0;
    }
    let rebar_on = vram_bytes > 0 && bar1_mapped_bytes >= vram_bytes;
    if rebar_on || bytesize <= XFER_PEER_BAR1_MAX_ALLOC {
        1
    } else {
        0
    }
}
/// Selects the `GCL6_VRAM_XFER` opcode for a single staged P2P leg.
///
/// Mirrors `gcl_nvcuda.c` lines 2952-2979.
/// Decides whether Case B (destination-stream) cross-GPU BAR1 push-copy can run
/// via zero-IOCTL UM GR0 copy SASS instead of KMD CE2 IOCTL_GCL6_VRAM_XFER (op=8).
#[inline]
pub const fn plan_peer_case_b_use_um_gr(
    src_va: u64,
    peer_dst_va: u64,
    byte_count: u64,
    copy_sass_ok: bool,
    um_ready: bool,
    push_va_ok: bool,
    no_um_gpfifo: bool,
) -> bool {
    !no_um_gpfifo
        && um_ready
        && push_va_ok
        && copy_sass_ok
        && byte_count >= 16
        && byte_count <= XFER_PEER_UM_GR_MAX_BYTES
        && ((src_va | peer_dst_va | byte_count) & 15) == 0
}

pub fn plan_peer_leg(
    has_uva: bool,
    off: u64,
    len: u64,
    is_write: bool,
    peer_enabled: bool,
    um_ready: bool,
) -> u32 {
    if has_uva && (len < 16 || ((off | len) & 15) != 0) {
        return XFER_OP_BYTE_CE;
    }
    if has_uva && is_write && peer_enabled && um_ready {
        return XFER_OP_CE2_H2D;
    }
    if has_uva {
        if is_write {
            XFER_OP_UVA_H2D
        } else {
            XFER_OP_UVA_D2H
        }
    } else if is_write {
        XFER_OP_STAGE_H2D
    } else {
        XFER_OP_STAGE_D2H
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn h2d_sync_all_routes_and_thresholds() {
        // 0 bytes -> NOOP
        let mut inp = H2dPlanIn::default();
        assert_eq!(plan_h2d(&inp).route, H2D_ROUTE_NOOP);

        // W32 route (4..=256, 4B aligned, um_ready + push_va + w32_on)
        inp.dst_va = 0x1000;
        inp.byte_count = 64;
        inp.flags = H2D_FLG_UM_READY | H2D_FLG_PUSH_VA | H2D_FLG_W32_ON;
        assert_eq!(plan_h2d(&inp).route, H2D_ROUTE_W32);

        // in_w32_fb suppresses W32; CE2_NB triggers when hw_pending + gr_all_nb + nb_graph_tag + ce2_live
        inp.flags |= H2D_FLG_IN_W32_FB | H2D_FLG_CE2_LIVE | H2D_FLG_HW_PENDING | H2D_FLG_GR_ALL_NB;
        inp.nb_graph_tag = 7;
        inp.unpin_cap = 16 << 20;
        let out = plan_h2d(&inp);
        assert_eq!(out.route, H2D_ROUTE_CE2_NB);
        assert_eq!(out.use_uva, 0);
        assert_ne!(out.rmw_flags & H2D_RMW_NEED_RING_ENSURE, 0);

        // UVA route when nb_graph_tag == 0
        inp.nb_graph_tag = 0;
        inp.uva_in = 0x9000_0000;
        let out = plan_h2d(&inp);
        assert_eq!(out.route, H2D_ROUTE_UVA);
        assert_eq!(out.use_uva, 1);

        // Ring single vs ping-pong (> 1 MiB with ce2_live)
        inp.uva_in = 0;
        inp.byte_count = 1 << 20; // == 1 MiB -> RING_SINGLE
        assert_eq!(plan_h2d(&inp).route, H2D_ROUTE_RING_SINGLE);
        inp.byte_count = (1 << 20) + 16; // > 1 MiB + ce2_live -> RING_PP
        assert_eq!(plan_h2d(&inp).route, H2D_ROUTE_RING_PP);

        // Exceeds unpin_cap -> STAGE_MDL
        inp.byte_count = 32 << 20;
        assert_eq!(plan_h2d(&inp).route, H2D_ROUTE_STAGE_MDL);
    }

    #[test]
    fn h2d_sync_mdl_alignment_rmw_and_prefix_tail() {
        // Unaligned small transfer within buf_len -> stack pad4k with head + tail RMW
        let inp = H2dPlanIn {
            dst_va: 0x1005,
            off: 5,
            buf_len: 128,
            src_host_ptr: 0x2000,
            byte_count: 10,
            uva_in: 0,
            unpin_cap: 0,
            flags: 0,
            nb_graph_tag: 0,
            ring_bank_bytes: 0,
            pad: 0,
        };
        let out = plan_h2d(&inp);
        assert_eq!(out.route, H2D_ROUTE_STAGE_MDL);
        assert_eq!(out.xoff, 0);
        assert_eq!(out.lead, 5);
        assert_eq!(out.send_len, 16);
        assert_eq!(out.tail_rem, 0);
        assert_ne!(out.rmw_flags & H2D_RMW_HEAD, 0);
        assert_ne!(out.rmw_flags & H2D_RMW_TAIL, 0);
        assert_ne!(out.rmw_flags & H2D_RMW_STACK_PAD, 0);

        // Large unaligned transfer > 4096 -> heap pad
        let inp_big = H2dPlanIn {
            off: 0,
            buf_len: 16384,
            src_host_ptr: 0x2004,
            byte_count: 4100,
            ..H2dPlanIn::default()
        };
        let out_big = plan_h2d(&inp_big);
        assert_eq!(out_big.send_len, 4112);
        assert_ne!(out_big.rmw_flags & H2D_RMW_HEAP_PAD, 0);
        assert_ne!(out_big.rmw_flags & H2D_RMW_TAIL, 0);

        // Exact buffer-end unaligned tail where compute_align16_window fails -> prefix + tail_rem
        let inp_tail = H2dPlanIn {
            off: 0,
            buf_len: 37,
            src_host_ptr: 0x2000,
            byte_count: 37,
            ..H2dPlanIn::default()
        };
        let out_tail = plan_h2d(&inp_tail);
        assert_eq!(out_tail.route, H2D_ROUTE_STAGE_MDL);
        assert_eq!(out_tail.xoff, 0);
        assert_eq!(out_tail.send_len, 32);
        assert_eq!(out_tail.tail_rem, 5);
        assert_ne!(out_tail.rmw_flags & H2D_RMW_HEAP_PAD, 0);
    }

    #[test]
    fn d2h_sync_all_routes_and_padding() {
        let mut inp = D2hPlanIn::default();
        assert_eq!(plan_d2h(&inp).route, D2H_ROUTE_NOOP);

        // UVA aligned
        inp.off = 16;
        inp.buf_len = 4096;
        inp.dst_host_ptr = 0x1000;
        inp.byte_count = 64;
        inp.uva_in = 0x8000;
        assert_eq!(plan_d2h(&inp).route, D2H_ROUTE_UVA);

        // UVA unaligned without ce2 -> falls through to STAGE_MDL with stack pad
        inp.off = 5;
        inp.byte_count = 10;
        inp.ce2_live = 0;
        let out = plan_d2h(&inp);
        assert_eq!(out.route, D2H_ROUTE_STAGE_MDL);
        assert_eq!(out.pad_mode, D2H_PAD_STACK_4K);
        assert_eq!(out.lead, 5);
        assert_eq!(out.pad_delta, 6); // 16 - 10

        // UVA unaligned with ce2 -> UVA
        inp.ce2_live = 1;
        assert_eq!(plan_d2h(&inp).route, D2H_ROUTE_UVA);

        // Unpinned staging when aligned and <= unpin_cap and !sticky_err
        inp.uva_in = 0;
        inp.off = 0;
        inp.byte_count = 4096;
        inp.unpin_cap = 1 << 20;
        assert_eq!(plan_d2h(&inp).route, D2H_ROUTE_STG);

        // sticky_err forces STAGE_MDL
        inp.sticky_err = 1;
        assert_eq!(plan_d2h(&inp).route, D2H_ROUTE_STAGE_MDL);

        // Zero-IOCTL UM GR0 D2H: tiny 4-byte token read to unpinned host -> UM_STG with 16B window
        let um_tiny = D2hPlanIn {
            off: 4,
            buf_len: 4096,
            dst_host_ptr: 0x1004,
            byte_count: 4,
            uva_in: 0,
            unpin_cap: 1 << 20,
            ce2_live: 1,
            sticky_err: 0,
            um_flags: D2H_FLG_UM_GR_COPY | D2H_FLG_BUF_VA_ALIGN16,
            pad: 0,
        };
        let o_tiny = plan_d2h(&um_tiny);
        assert_eq!(o_tiny.route, D2H_ROUTE_UM_STG);
        assert_eq!(o_tiny.lead, 4);
        assert_eq!(o_tiny.pad_delta, 12);

        // Zero-IOCTL UM GR0 D2H: aligned UVA <= 2 MiB -> UM_UVA (covers full LLM vocab logits)
        let um_uva = D2hPlanIn {
            off: 0,
            buf_len: 4 << 20,
            dst_host_ptr: 0x2000,
            byte_count: 1 << 20,
            uva_in: 0x8000,
            unpin_cap: 2 << 20,
            ce2_live: 1,
            sticky_err: 0,
            um_flags: D2H_FLG_UM_GR_COPY | D2H_FLG_BUF_VA_ALIGN16 | D2H_FLG_SRC_VA_ALIGN16,
            pad: 0,
        };
        assert_eq!(plan_d2h(&um_uva).route, D2H_ROUTE_UM_UVA);
        let um_uva_2m = D2hPlanIn { byte_count: XFER_D2H_UM_MAX_BYTES, ..um_uva };
        assert_eq!(plan_d2h(&um_uva_2m).route, D2H_ROUTE_UM_UVA);
        let um_stg_2m = D2hPlanIn { uva_in: 0, byte_count: XFER_D2H_UM_MAX_BYTES, ..um_uva };
        assert_eq!(plan_d2h(&um_stg_2m).route, D2H_ROUTE_UM_STG);

        // > 2 MiB falls back to CE2 UVA
        let um_large = D2hPlanIn { byte_count: XFER_D2H_UM_MAX_BYTES + 16, ..um_uva };
        assert_eq!(plan_d2h(&um_large).route, D2H_ROUTE_UVA);

        // sticky_err disables UM_STG / UM_UVA
        let um_err = D2hPlanIn { sticky_err: 1, ..um_tiny };
        assert_eq!(plan_d2h(&um_err).route, D2H_ROUTE_STAGE_MDL);

        // Case B peer UM GR0 push-copy eligibility
        assert!(plan_peer_case_b_use_um_gr(0x1000, 0x2000, 16_384, true, true, true, false));
        assert!(plan_peer_case_b_use_um_gr(0x1000, 0x2000, XFER_PEER_UM_GR_MAX_BYTES, true, true, true, false));
        assert!(!plan_peer_case_b_use_um_gr(0x1000, 0x2000, XFER_PEER_UM_GR_MAX_BYTES + 16, true, true, true, false));
        assert!(!plan_peer_case_b_use_um_gr(0x1004, 0x2000, 16_384, true, true, true, false));
        assert!(!plan_peer_case_b_use_um_gr(0x1000, 0x2000, 16_384, false, true, true, false));
        assert!(!plan_peer_case_b_use_um_gr(0x1000, 0x2000, 16_384, true, true, true, true));
    }

    #[test]
    fn h2d_and_d2h_async_routes_and_sync_flags() {
        // H2D async W32
        let mut h = H2dAsyncPlanIn {
            dst_va: 0x1000,
            src_host_ptr: 0x2000,
            byte_count: 128,
            uva_in: 0,
            stream_id: 1,
            last_gr_stream: 1,
            flags: H2DA_FLG_W32_ON | H2DA_FLG_UM_READY | H2DA_FLG_PUSH_VA,
            ring_bank_bytes: 0,
        };
        assert_eq!(plan_h2d_async(&h).route, H2DA_ROUTE_W32);

        // H2D async CE2 UVA (>= 64 KiB) with same-stream pending GR -> need_gr_sync = 1
        h.byte_count = 65_536;
        h.uva_in = 0x9000;
        h.flags |= H2DA_FLG_CE2_LIVE | H2DA_FLG_HW_PENDING;
        let out = plan_h2d_async(&h);
        assert_eq!(out.route, H2DA_ROUTE_CE2_UVA);
        assert_eq!(out.need_gr_sync, 1);

        // Independent graph suppresses need_gr_sync
        h.flags |= H2DA_FLG_INDEPENDENT;
        assert_eq!(plan_h2d_async(&h).need_gr_sync, 0);

        // H2D async RING_CE2 (different stream, hw_pending, ce2_live, <= 1 MiB)
        h.uva_in = 0;
        h.byte_count = 1024;
        h.stream_id = 2;
        h.last_gr_stream = 1;
        let out = plan_h2d_async(&h);
        assert_eq!(out.route, H2DA_ROUTE_RING_CE2);
        assert_eq!(out.can_fallback_batch, 1);

        // H2D async RING_BATCH with trailing 8B -> tail_w32_cnt = 2
        h.stream_id = 1;
        h.byte_count = 1032; // 1024 + 8
        let out = plan_h2d_async(&h);
        assert_eq!(out.route, H2DA_ROUTE_RING_BATCH);
        assert_eq!(out.n16, 1024);
        assert_eq!(out.tail_rem, 8);
        assert_eq!(out.tail_w32_cnt, 2);

        // D2H async: CE2 UVA (> 2 MiB), BATCH_D2D (<= 2 MiB aligned), SYNC_FALLBACK
        let d_ce2 = D2hAsyncPlanIn {
            dst_host_ptr: 0x1000,
            src_va: 0x2000,
            byte_count: XFER_D2H_UM_MAX_BYTES + 16,
            has_uva: 1,
            ce2_live: 1,
        };
        let o = plan_d2h_async(&d_ce2);
        assert_eq!(o.route, D2HA_ROUTE_CE2_UVA);
        assert_eq!(o.can_fallback_batch, 1);

        let d_batch = D2hAsyncPlanIn {
            byte_count: 4096,
            ..d_ce2
        };
        assert_eq!(plan_d2h_async(&d_batch).route, D2HA_ROUTE_BATCH_D2D);
        let d_batch_512k = D2hAsyncPlanIn {
            byte_count: 512 << 10,
            ..d_ce2
        };
        assert_eq!(plan_d2h_async(&d_batch_512k).route, D2HA_ROUTE_BATCH_D2D);
        let d_batch_2m = D2hAsyncPlanIn {
            byte_count: XFER_D2H_UM_MAX_BYTES,
            ..d_ce2
        };
        assert_eq!(plan_d2h_async(&d_batch_2m).route, D2HA_ROUTE_BATCH_D2D);

        let d_fb = D2hAsyncPlanIn {
            has_uva: 0,
            ..d_batch
        };
        assert_eq!(plan_d2h_async(&d_fb).route, D2HA_ROUTE_SYNC_FALLBACK);
    }

    #[test]
    fn peer_bar1_direct_slide_and_staged_chunk_thresholds() {
        let mut p = PeerPlanIn {
            dst_vram_pa: 0x1_0000_0000,
            dst_off: 0x1000,
            byte_count: 1 << 20,
            dst_bar1_pa: 0xF000_0000,
            dst_bar1_mapped_base: 0x1_0000_0000,
            dst_bar1_mapped_bytes: 256 << 20,
            flags: PEER_FLG_ACTIVE
                | PEER_FLG_GRAPH_COPY
                | PEER_FLG_DST_NE_CUR
                | PEER_FLG_SRC_UVA0
                | PEER_FLG_DST_UVA0
                | PEER_FLG_SRC_UVA1
                | PEER_FLG_DST_UVA1,
            peer_imported_count: 0,
            default_chunk: 0,
        };

        // Direct BAR1 hit
        let out = plan_peer(&p);
        assert_eq!(out.route, PEER_ROUTE_BAR1_DIRECT);
        assert_eq!(out.skip_dst_sync, 1);
        assert_eq!(out.bar1_off, 0x1000);
        assert_eq!(out.chunk_bytes, 2 << 20);
        assert_eq!(out.single_shot, 1);

        // Outside current BAR1 window, unlocked -> BAR1_SLIDE
        p.dst_vram_pa = 0x2_0000_0000;
        let out = plan_peer(&p);
        assert_eq!(out.route, PEER_ROUTE_BAR1_SLIDE);
        assert_eq!(out.need_bar1_slide, 1);

        // Locked VA prevents slide -> STAGED_UVA with chunk thresholds
        p.flags |= PEER_FLG_VA_LOCKED;
        p.byte_count = 4 << 20; // <= 12 MiB -> 1 MiB chunk
        let out = plan_peer(&p);
        assert_eq!(out.route, PEER_ROUTE_STAGED_UVA);
        assert_eq!(out.chunk_bytes, 1 << 20);
        assert_eq!(out.single_shot, 0);

        p.byte_count = 20 << 20; // <= 24 MiB -> 2 MiB chunk
        assert_eq!(plan_peer(&p).chunk_bytes, 2 << 20);

        p.byte_count = 32 << 20; // > 24 MiB -> 4 MiB chunk
        assert_eq!(plan_peer(&p).chunk_bytes, 4 << 20);

        // Without UVA -> STAGED_HOST with 8 MiB default chunk
        p.flags &= !(PEER_FLG_SRC_UVA0 | PEER_FLG_DST_UVA0);
        let out = plan_peer(&p);
        assert_eq!(out.route, PEER_ROUTE_STAGED_HOST);
        assert_eq!(out.chunk_bytes, 8 << 20);
        assert_eq!(out.use_uva, 0);
    }

    #[test]
    fn peer_leg_op_matrix() {
        // UVA odd length or offset -> BYTE_CE (9)
        assert_eq!(plan_peer_leg(true, 0, 8, false, false, false), XFER_OP_BYTE_CE);
        assert_eq!(plan_peer_leg(true, 4, 64, true, true, true), XFER_OP_BYTE_CE);

        // UVA aligned write with peer_enabled + um_ready -> CE2_H2D (7)
        assert_eq!(plan_peer_leg(true, 0, 64, true, true, true), XFER_OP_CE2_H2D);

        // UVA aligned write without peer_enabled or um_ready -> UVA_H2D (6)
        assert_eq!(plan_peer_leg(true, 0, 64, true, false, true), XFER_OP_UVA_H2D);
        assert_eq!(plan_peer_leg(true, 0, 64, true, true, false), XFER_OP_UVA_H2D);

        // UVA aligned read -> UVA_D2H (5)
        assert_eq!(plan_peer_leg(true, 0, 64, false, true, true), XFER_OP_UVA_D2H);

        // Non-UVA write -> STAGE_H2D (3), read -> STAGE_D2H (2)
        assert_eq!(plan_peer_leg(false, 0, 64, true, true, true), XFER_OP_STAGE_H2D);
        assert_eq!(plan_peer_leg(false, 0, 64, false, true, true), XFER_OP_STAGE_D2H);
    }

    #[test]
    fn peer_caps_import_offset_and_alloc_prefer_bar1() {
        let mut caps = GclRsPeerCapsIn {
            src_dev: 0,
            dst_dev: 1,
            dst_bar1_pa: 0x700_B000_0000,
            dst_bar1_mapped_base: 0x2000_0000,
            dst_bar1_mapped_bytes: 256 << 20,
            env_override: -1,
        };
        assert!(peer_can_access(&caps));
        assert_eq!(peer_get_attribute(&caps, 1), Ok(1));
        assert_eq!(peer_get_attribute(&caps, 2), Ok(1));
        assert_eq!(peer_get_attribute(&caps, 3), Ok(0));
        assert_eq!(peer_get_attribute(&caps, 4), Ok(0));
        assert_eq!(peer_get_attribute(&caps, 99), Err(CUDA_ERROR_INVALID_VALUE));

        caps.env_override = 0;
        assert!(!peer_can_access(&caps));
        assert_eq!(peer_get_attribute(&caps, 2), Ok(0));

        caps.env_override = 1;
        caps.dst_dev = 0;
        assert!(!peer_can_access(&caps));
        assert_eq!(peer_get_attribute(&caps, 2), Ok(0));

        assert_eq!(
            peer_import_offset(0x2010_0000, 4096, 0x700_B000_0000, 0x2000_0000, 256 << 20, 0, 1),
            Some(0x700_B010_0000)
        );
        assert_eq!(
            peer_import_offset(0x2010_0000, 4096, 0x700_B000_0000, 0x2000_0000, 256 << 20, 0, 0),
            None
        );
        assert_eq!(
            peer_import_offset(0x3000_0000, 4096, 0x700_B000_0000, 0x2000_0000, 256 << 20, 0, 1),
            None
        );

        const MIB: u64 = 1 << 20;
        const GIB: u64 = 1 << 30;
        assert_eq!(alloc_prefer_bar1(24 * MIB, 1, 0b10, 1, 256 * MIB, 24 * GIB), 0);
        assert_eq!(alloc_prefer_bar1(24 * MIB, 2, 0, 0, 256 * MIB, 24 * GIB), 0);
        assert_eq!(alloc_prefer_bar1(24 * MIB, 2, 0b10, 0, 256 * MIB, 24 * GIB), 1);
        assert_eq!(alloc_prefer_bar1((64 * MIB) + 16, 2, 0b10, 0, 256 * MIB, 24 * GIB), 1);
        assert_eq!(alloc_prefer_bar1(128 * MIB, 2, 0b10, 1, 256 * MIB, 24 * GIB), 0);
        assert_eq!(alloc_prefer_bar1(128 * MIB, 2, 0b10, 0, 24 * GIB, 24 * GIB), 1);
    }

    #[test]
    fn peer_plan_slide_by_imported_count_and_ce2_push() {
        let mut p = PeerPlanIn {
            dst_vram_pa: 0x2_0000_0000,
            dst_off: 0,
            byte_count: 24 << 20,
            dst_bar1_pa: 0x700_B000_0000,
            dst_bar1_mapped_base: 0x1_0000_0000,
            dst_bar1_mapped_bytes: 256 << 20,
            flags: PEER_FLG_ACTIVE | PEER_FLG_PREFER_CE2_PUSH | PEER_FLG_SRC_UVA0 | PEER_FLG_DST_UVA0,
            peer_imported_count: 0,
            default_chunk: 0,
        };
        let out = plan_peer(&p);
        assert_eq!(out.route, PEER_ROUTE_BAR1_SLIDE);
        assert_eq!(out.need_bar1_slide, 1);
        assert_eq!(out.single_shot, 1);

        p.peer_imported_count = 3;
        let out2 = plan_peer(&p);
        assert_ne!(out2.route, PEER_ROUTE_BAR1_SLIDE);
        assert_eq!(out2.need_bar1_slide, 0);
    }
}
