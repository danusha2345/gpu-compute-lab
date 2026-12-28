//! Graph auxiliary-node ownership lifecycle, slot allocation policy, and clone flag propagation.
//!
//! Pure `#![no_std]`, panic-free state-machine helpers called from `win/gcl_kmdf/gcl_nvcuda.c`
//! to guarantee double-free prevention, capacity bounds enforcement, and safe clone ownership
//! transfer across all graph auxiliary node kinds.

/// Maximum number of nodes per CUDA graph in `gcl_nvcuda.c`.
pub const GCL_MAX_GRAPH_NODES: u32 = 4096;

/// Aux flag bit 0: `aux.src` points to a heap-allocated buffer owned by the graph node.
pub const GCL_AUX_FLAG_OWNED_SRC: u8 = 0x01;

/// Aux node kind: child graph (`src` = `CUgraphExec`, `dst` = `CUgraph`).
pub const GCL_AUX_KIND_CHILD_GRAPH: u8 = 11;
/// Aux node kind: 2D memcpy (`w * h` bytes when `OWNED_SRC` is set).
pub const GCL_AUX_KIND_MEMCPY_2D: u8 = 14;
/// Aux node kind: conditional node (`src` = refcounted `gcl_cond_node*`).
pub const GCL_AUX_KIND_COND: u8 = 18;
/// Aux node kind: external/extended kernel param blob (`src` = heap blob).
pub const GCL_AUX_KIND_EXT_BLOB: u8 = 19;

/// No heap/handle release required.
pub const GCL_AUX_REL_NONE: u32 = 0;
/// Free owned heap buffer at `aux.src`.
pub const GCL_AUX_REL_FREE_SRC: u32 = 1;
/// Decrement refcount on `gcl_cond_node` at `aux.src` and destroy bodies/free on 0.
pub const GCL_AUX_REL_COND_DECREF: u32 = 2;
/// Destroy child graph `CUgraphExec` (`aux.src`) and/or `CUgraph` (`aux.dst`).
pub const GCL_AUX_REL_CHILD_GRAPH: u32 = 3;

/// Shallow copy; clear `GCL_AUX_FLAG_OWNED_SRC` on destination.
pub const GCL_AUX_CLONE_BORROW: u32 = 0;
/// Deep-copy `copy_bytes` from `src.src` into a fresh heap allocation; set `OWNED_SRC`.
pub const GCL_AUX_CLONE_DEEP_COPY_SRC: u32 = 1;
/// Increment refcount on `gcl_cond_node` at `src.src`; set `OWNED_SRC`.
pub const GCL_AUX_CLONE_COND_INCREF: u32 = 2;
/// Child graph clone: zero `dst.src`, clear `OWNED_SRC`, and clone `src.dst` if non-null.
pub const GCL_AUX_CLONE_CHILD_GRAPH: u32 = 3;

/// Error code: success (`CUDA_SUCCESS`).
pub const GCL_SLOT_ERR_OK: i32 = 0;
/// Error code: invalid argument / null graph (`CUDA_ERROR_INVALID_VALUE`).
pub const GCL_SLOT_ERR_INVALID: i32 = 1;
/// Error code: graph node table full (`CUDA_ERROR_OUT_OF_MEMORY`).
pub const GCL_SLOT_ERR_OOM: i32 = 2;

/// Release plan for a single `gcl_graph_aux` entry.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GclAuxReleasePlan {
    pub action: u32,
    pub clear_src: u8,
    pub clear_dst: u8,
    pub destroy_src_exec: u8,
    pub destroy_dst_graph: u8,
    pub new_flags: u8,
    pub _pad: [u8; 7],
}

/// Slot allocation plan for appending a node to a graph.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GclSlotAllocPlan {
    pub ok: i32,
    pub slot_idx: u32,
    pub new_count: u32,
    pub err_code: i32,
}

/// Clone ownership & flag propagation plan for duplicating a `gcl_graph_aux` entry.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GclAuxClonePlan {
    pub action: u32,
    pub new_flags: u8,
    pub zero_dst_src: u8,
    pub clone_dst_graph: u8,
    pub overflow: u8,
    pub copy_bytes: u64,
    pub _pad: u64,
}

const _: [(); 16] = [(); core::mem::size_of::<GclAuxReleasePlan>()];
const _: [(); 16] = [(); core::mem::size_of::<GclSlotAllocPlan>()];
const _: [(); 24] = [(); core::mem::size_of::<GclAuxClonePlan>()];

/// Computes the safe release plan for a graph aux node, ensuring `GCL_AUX_FLAG_OWNED_SRC`
/// is always cleared and repeated calls on the post-release state are idempotent no-ops.
#[inline]
pub const fn plan_aux_release(kind: u8, flags: u8, src: u64, dst: u64) -> GclAuxReleasePlan {
    let cleared_flags = flags & !GCL_AUX_FLAG_OWNED_SRC;

    if kind == GCL_AUX_KIND_COND && src != 0 {
        return GclAuxReleasePlan {
            action: GCL_AUX_REL_COND_DECREF,
            clear_src: 1,
            clear_dst: 0,
            destroy_src_exec: 0,
            destroy_dst_graph: 0,
            new_flags: cleared_flags,
            _pad: [0; 7],
        };
    }

    if kind == GCL_AUX_KIND_CHILD_GRAPH {
        let has_src = if src != 0 { 1 } else { 0 };
        let has_dst = if dst != 0 { 1 } else { 0 };
        let action = if has_src != 0 || has_dst != 0 {
            GCL_AUX_REL_CHILD_GRAPH
        } else {
            GCL_AUX_REL_NONE
        };
        return GclAuxReleasePlan {
            action,
            clear_src: has_src,
            clear_dst: has_dst,
            destroy_src_exec: has_src,
            destroy_dst_graph: has_dst,
            new_flags: cleared_flags,
            _pad: [0; 7],
        };
    }

    if (flags & GCL_AUX_FLAG_OWNED_SRC) != 0 {
        return GclAuxReleasePlan {
            action: if src != 0 {
                GCL_AUX_REL_FREE_SRC
            } else {
                GCL_AUX_REL_NONE
            },
            clear_src: 1,
            clear_dst: 0,
            destroy_src_exec: 0,
            destroy_dst_graph: 0,
            new_flags: cleared_flags,
            _pad: [0; 7],
        };
    }

    GclAuxReleasePlan {
        action: GCL_AUX_REL_NONE,
        clear_src: 0,
        clear_dst: 0,
        destroy_src_exec: 0,
        destroy_dst_graph: 0,
        new_flags: cleared_flags,
        _pad: [0; 7],
    }
}

/// Computes the slot allocation plan for inserting a new node into a graph with capacity `max_nodes`.
#[inline]
pub const fn plan_alloc_slot(has_graph: bool, current_count: u32, max_nodes: u32) -> GclSlotAllocPlan {
    if !has_graph {
        return GclSlotAllocPlan {
            ok: 0,
            slot_idx: u32::MAX,
            new_count: current_count,
            err_code: GCL_SLOT_ERR_INVALID,
        };
    }
    let eff_max = if max_nodes > GCL_MAX_GRAPH_NODES {
        GCL_MAX_GRAPH_NODES
    } else {
        max_nodes
    };
    if eff_max == 0 || current_count >= eff_max {
        return GclSlotAllocPlan {
            ok: 0,
            slot_idx: u32::MAX,
            new_count: current_count,
            err_code: GCL_SLOT_ERR_OOM,
        };
    }
    GclSlotAllocPlan {
        ok: 1,
        slot_idx: current_count,
        new_count: current_count + 1,
        err_code: GCL_SLOT_ERR_OK,
    }
}

/// Computes the clone ownership and flag propagation plan when duplicating `src` into `dst`.
#[inline]
pub const fn plan_clone_aux_flags(
    kind: u8,
    src_flags: u8,
    src: u64,
    dst: u64,
    len: u64,
    w: u32,
    h: u32,
) -> GclAuxClonePlan {
    let cleared_flags = src_flags & !GCL_AUX_FLAG_OWNED_SRC;

    if kind == GCL_AUX_KIND_COND && src != 0 {
        return GclAuxClonePlan {
            action: GCL_AUX_CLONE_COND_INCREF,
            new_flags: src_flags | GCL_AUX_FLAG_OWNED_SRC,
            zero_dst_src: 0,
            clone_dst_graph: 0,
            overflow: 0,
            copy_bytes: 0,
            _pad: 0,
        };
    }

    if kind == GCL_AUX_KIND_CHILD_GRAPH {
        return GclAuxClonePlan {
            action: GCL_AUX_CLONE_CHILD_GRAPH,
            new_flags: cleared_flags,
            zero_dst_src: 1,
            clone_dst_graph: if dst != 0 { 1 } else { 0 },
            overflow: 0,
            copy_bytes: 0,
            _pad: 0,
        };
    }

    if (src_flags & GCL_AUX_FLAG_OWNED_SRC) != 0 && src != 0 {
        let bytes_opt = if kind == GCL_AUX_KIND_MEMCPY_2D {
            (w as u64).checked_mul(h as u64)
        } else {
            Some(len)
        };
        match bytes_opt {
            Some(bytes) if bytes > 0 => GclAuxClonePlan {
                action: GCL_AUX_CLONE_DEEP_COPY_SRC,
                new_flags: src_flags | GCL_AUX_FLAG_OWNED_SRC,
                zero_dst_src: 0,
                clone_dst_graph: 0,
                overflow: 0,
                copy_bytes: bytes,
                _pad: 0,
            },
            Some(_) => GclAuxClonePlan {
                action: GCL_AUX_CLONE_BORROW,
                new_flags: cleared_flags,
                zero_dst_src: 0,
                clone_dst_graph: 0,
                overflow: 0,
                copy_bytes: 0,
                _pad: 0,
            },
            None => GclAuxClonePlan {
                action: GCL_AUX_CLONE_BORROW,
                new_flags: cleared_flags,
                zero_dst_src: 1,
                clone_dst_graph: 0,
                overflow: 1,
                copy_bytes: 0,
                _pad: 0,
            },
        }
    } else {
        GclAuxClonePlan {
            action: GCL_AUX_CLONE_BORROW,
            new_flags: cleared_flags,
            zero_dst_src: 0,
            clone_dst_graph: 0,
            overflow: 0,
            copy_bytes: 0,
            _pad: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_owned_vs_borrowed_and_double_free_prevention() {
        // Owned heap snapshot (kind=3 H2D)
        let owned = plan_aux_release(3, GCL_AUX_FLAG_OWNED_SRC | 0x04, 0x1000_2000, 0x8000);
        assert_eq!(owned.action, GCL_AUX_REL_FREE_SRC);
        assert_eq!(owned.clear_src, 1);
        assert_eq!(owned.clear_dst, 0);
        assert_eq!(owned.new_flags, 0x04); // OWNED_SRC cleared, other bits preserved

        // Second release on post-release state must be a no-op (prevents double-free)
        let second = plan_aux_release(3, owned.new_flags, 0, 0x8000);
        assert_eq!(second.action, GCL_AUX_REL_NONE);
        assert_eq!(second.clear_src, 0);
        assert_eq!(second.new_flags, 0x04);

        // Even if caller forgets to zero src, cleared OWNED_SRC prevents double-free
        let stale_ptr = plan_aux_release(3, owned.new_flags, 0x1000_2000, 0x8000);
        assert_eq!(stale_ptr.action, GCL_AUX_REL_NONE);

        // Borrowed (pinned) src pointer must never be freed
        let borrowed = plan_aux_release(3, 0, 0x2000_3000, 0x9000);
        assert_eq!(borrowed.action, GCL_AUX_REL_NONE);
        assert_eq!(borrowed.clear_src, 0);
        assert_eq!(borrowed.new_flags, 0);

        // Owned flag with null src: clear flag without freeing null
        let null_owned = plan_aux_release(19, GCL_AUX_FLAG_OWNED_SRC, 0, 0);
        assert_eq!(null_owned.action, GCL_AUX_REL_NONE);
        assert_eq!(null_owned.clear_src, 1);
        assert_eq!(null_owned.new_flags, 0);
    }

    #[test]
    fn release_cond_and_child_graph_nodes() {
        // Conditional node (kind=18)
        let cond = plan_aux_release(GCL_AUX_KIND_COND, GCL_AUX_FLAG_OWNED_SRC, 0xABCD_0000, 0);
        assert_eq!(cond.action, GCL_AUX_REL_COND_DECREF);
        assert_eq!(cond.clear_src, 1);
        assert_eq!(cond.new_flags, 0);

        // Re-releasing cleared conditional node is a no-op
        let cond2 = plan_aux_release(GCL_AUX_KIND_COND, cond.new_flags, 0, 0);
        assert_eq!(cond2.action, GCL_AUX_REL_NONE);

        // Child graph node with both exec and graph handles
        let child = plan_aux_release(GCL_AUX_KIND_CHILD_GRAPH, GCL_AUX_FLAG_OWNED_SRC, 0x1111, 0x2222);
        assert_eq!(child.action, GCL_AUX_REL_CHILD_GRAPH);
        assert_eq!(child.destroy_src_exec, 1);
        assert_eq!(child.destroy_dst_graph, 1);
        assert_eq!(child.clear_src, 1);
        assert_eq!(child.clear_dst, 1);
        assert_eq!(child.new_flags, 0);

        // Child graph node with only graph handle (no exec yet)
        let child_only_dst = plan_aux_release(GCL_AUX_KIND_CHILD_GRAPH, 0, 0, 0x2222);
        assert_eq!(child_only_dst.action, GCL_AUX_REL_CHILD_GRAPH);
        assert_eq!(child_only_dst.destroy_src_exec, 0);
        assert_eq!(child_only_dst.destroy_dst_graph, 1);

        // Re-releasing cleared child graph is a no-op
        let child_empty = plan_aux_release(GCL_AUX_KIND_CHILD_GRAPH, 0, 0, 0);
        assert_eq!(child_empty.action, GCL_AUX_REL_NONE);
    }

    #[test]
    fn slot_allocation_capacity_bounds() {
        // Null graph rejected
        let no_g = plan_alloc_slot(false, 0, GCL_MAX_GRAPH_NODES);
        assert_eq!(no_g.ok, 0);
        assert_eq!(no_g.slot_idx, u32::MAX);
        assert_eq!(no_g.err_code, GCL_SLOT_ERR_INVALID);

        // Zero capacity rejected
        let zero_cap = plan_alloc_slot(true, 0, 0);
        assert_eq!(zero_cap.ok, 0);
        assert_eq!(zero_cap.err_code, GCL_SLOT_ERR_OOM);

        // First slot
        let s0 = plan_alloc_slot(true, 0, GCL_MAX_GRAPH_NODES);
        assert_eq!(s0.ok, 1);
        assert_eq!(s0.slot_idx, 0);
        assert_eq!(s0.new_count, 1);
        assert_eq!(s0.err_code, GCL_SLOT_ERR_OK);

        // Last valid slot (4095)
        let last = plan_alloc_slot(true, GCL_MAX_GRAPH_NODES - 1, GCL_MAX_GRAPH_NODES);
        assert_eq!(last.ok, 1);
        assert_eq!(last.slot_idx, GCL_MAX_GRAPH_NODES - 1);
        assert_eq!(last.new_count, GCL_MAX_GRAPH_NODES);

        // Full (4096) rejected even if caller passes larger max_nodes
        let full = plan_alloc_slot(true, GCL_MAX_GRAPH_NODES, GCL_MAX_GRAPH_NODES + 100);
        assert_eq!(full.ok, 0);
        assert_eq!(full.slot_idx, u32::MAX);
        assert_eq!(full.new_count, GCL_MAX_GRAPH_NODES);
        assert_eq!(full.err_code, GCL_SLOT_ERR_OOM);

        // Overflow guard at u32::MAX
        let max_cnt = plan_alloc_slot(true, u32::MAX, u32::MAX);
        assert_eq!(max_cnt.ok, 0);
        assert_eq!(max_cnt.err_code, GCL_SLOT_ERR_OOM);
    }

    #[test]
    fn clone_aux_flags_ownership_transfer() {
        // Owned 1D buffer deep-copied with OWNED_SRC preserved
        let c1 = plan_clone_aux_flags(3, GCL_AUX_FLAG_OWNED_SRC, 0x5000, 0x6000, 4096, 0, 0);
        assert_eq!(c1.action, GCL_AUX_CLONE_DEEP_COPY_SRC);
        assert_eq!(c1.copy_bytes, 4096);
        assert_eq!(c1.new_flags, GCL_AUX_FLAG_OWNED_SRC);
        assert_eq!(c1.overflow, 0);

        // Owned 2D memcpy uses w * h bytes
        let c2d = plan_clone_aux_flags(
            GCL_AUX_KIND_MEMCPY_2D,
            GCL_AUX_FLAG_OWNED_SRC,
            0x7000,
            0x8000,
            9999,
            256,
            64,
        );
        assert_eq!(c2d.action, GCL_AUX_CLONE_DEEP_COPY_SRC);
        assert_eq!(c2d.copy_bytes, 256 * 64);
        assert_eq!(c2d.new_flags, GCL_AUX_FLAG_OWNED_SRC);

        // Owned 1D buffer with zero length drops OWNED_SRC (no 0-byte malloc)
        let czero = plan_clone_aux_flags(19, GCL_AUX_FLAG_OWNED_SRC, 0x5000, 0, 0, 0, 0);
        assert_eq!(czero.action, GCL_AUX_CLONE_BORROW);
        assert_eq!(czero.new_flags, 0);
        assert_eq!(czero.copy_bytes, 0);

        // Borrowed src stays borrowed (OWNED_SRC cleared)
        let cborrow = plan_clone_aux_flags(3, 0, 0x5000, 0x6000, 1024, 0, 0);
        assert_eq!(cborrow.action, GCL_AUX_CLONE_BORROW);
        assert_eq!(cborrow.new_flags, 0);

        // Conditional node increments refcount and sets OWNED_SRC
        let ccond = plan_clone_aux_flags(GCL_AUX_KIND_COND, 0, 0xCAFE_0000, 0, 0, 0, 0);
        assert_eq!(ccond.action, GCL_AUX_CLONE_COND_INCREF);
        assert_eq!(ccond.new_flags, GCL_AUX_FLAG_OWNED_SRC);

        // Child graph zeroes exec (src), clears OWNED_SRC, and requests graph clone for dst
        let cchild = plan_clone_aux_flags(
            GCL_AUX_KIND_CHILD_GRAPH,
            GCL_AUX_FLAG_OWNED_SRC,
            0x1111,
            0x2222,
            0,
            0,
            0,
        );
        assert_eq!(cchild.action, GCL_AUX_CLONE_CHILD_GRAPH);
        assert_eq!(cchild.zero_dst_src, 1);
        assert_eq!(cchild.clone_dst_graph, 1);
        assert_eq!(cchild.new_flags, 0);
    }
}
