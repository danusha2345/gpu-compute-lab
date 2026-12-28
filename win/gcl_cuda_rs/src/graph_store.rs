//! Graph auxiliary-node ownership lifecycle, slot allocation policy, and clone flag propagation.
//!
//! Pure `#![no_std]`, panic-free state-machine helpers called from `win/gcl_kmdf/gcl_nvcuda.c`
//! to guarantee double-free prevention, capacity bounds enforcement, and safe clone ownership
//! transfer across all graph auxiliary node kinds.

/// Maximum number of nodes per CUDA graph in `gcl_nvcuda.c`.
pub const GCL_MAX_GRAPH_NODES: u32 = 4096;
/// Maximum number of edges per CUDA graph (`4 * GCL_MAX_GRAPH_NODES`).
pub const GCL_MAX_GRAPH_EDGES: u32 = 4 * GCL_MAX_GRAPH_NODES;

/// CUDA `CUgraphExecUpdateResult` values.
pub const GCL_GRAPH_UPDATE_SUCCESS: u32 = 0;
pub const GCL_GRAPH_UPDATE_ERROR: u32 = 1;
pub const GCL_GRAPH_UPDATE_TOPOLOGY_CHANGED: u32 = 2;
pub const GCL_GRAPH_UPDATE_NODE_TYPE_CHANGED: u32 = 3;

/// CUDA error codes returned by graph exec-update and stream-capture validators.
pub const GCL_CUDA_SUCCESS: i32 = 0;
pub const GCL_CUDA_ERROR_INVALID_VALUE: i32 = 1;
pub const GCL_CUDA_ERROR_STREAM_CAPTURE_UNSUPPORTED: i32 = 900;
pub const GCL_CUDA_ERROR_STREAM_CAPTURE_INVALIDATED: i32 = 901;
pub const GCL_CUDA_ERROR_STREAM_CAPTURE_UNMATCHED: i32 = 903;
pub const GCL_CUDA_ERROR_GRAPH_EXEC_UPDATE_FAILURE: i32 = 910;

/// CUDA `CUstreamCaptureMode` values.
pub const GCL_CAPTURE_MODE_GLOBAL: i32 = 0;
pub const GCL_CAPTURE_MODE_THREAD_LOCAL: i32 = 1;
pub const GCL_CAPTURE_MODE_RELAXED: i32 = 2;

/// CUDA `CUstreamCaptureStatus` values.
pub const GCL_CAPTURE_STATUS_NONE: u32 = 0;
pub const GCL_CAPTURE_STATUS_ACTIVE: u32 = 1;
pub const GCL_CAPTURE_STATUS_INVALIDATED: u32 = 2;

/// Capture mode validator operations.
pub const GCL_CAPTURE_OP_BEGIN: u32 = 0;
pub const GCL_CAPTURE_OP_END: u32 = 1;
pub const GCL_CAPTURE_OP_QUERY: u32 = 2;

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

/// FFI input descriptor for `gcl_cuda_rs_graph_exec_update_plan`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct GclGraphExecUpdateInput {
    pub old_node_count: u32,
    pub new_node_count: u32,
    pub old_edge_count: u32,
    pub new_edge_count: u32,
    pub aux_stride: u32,
    pub aux_kind_off: u32,
    pub aux_orig_kind_off: u32,
    pub _pad: u32,
    pub old_edges: *const u32,
    pub new_edges: *const u32,
    pub old_aux: *const u8,
    pub new_aux: *const u8,
    pub old_node_stream: *const u8,
    pub new_node_stream: *const u8,
    pub old_node_max_xdep: *const i32,
    pub new_node_max_xdep: *const i32,
}

/// Output plan from `gcl_cuda_rs_graph_exec_update_plan`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GclGraphExecUpdatePlan {
    pub update_result: u32,
    pub cuda_rc: i32,
    pub error_node_idx: u32,
    pub kernel_node_count: u32,
    pub aux_node_count: u32,
    pub fast_patch_eligible: u8,
    pub needs_reinstantiate: u8,
    pub _pad: [u8; 2],
}

/// Output plan from `gcl_cuda_rs_graph_validate_capture_mode`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GclCaptureModePlan {
    pub cuda_rc: i32,
    pub next_state: u32,
    pub capture_status: u32,
    pub effective_mode: i32,
}

const _: [(); 16] = [(); core::mem::size_of::<GclAuxReleasePlan>()];
const _: [(); 16] = [(); core::mem::size_of::<GclSlotAllocPlan>()];
const _: [(); 24] = [(); core::mem::size_of::<GclAuxClonePlan>()];
const _: [(); 24] = [(); core::mem::size_of::<GclGraphExecUpdatePlan>()];
const _: [(); 16] = [(); core::mem::size_of::<GclCaptureModePlan>()];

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

/// Compares old (`CUgraphExec`) vs new (`CUgraph`) node counts, edge counts, edge lists,
/// aux-node kinds (respecting fused `orig_kind`), and per-node stream/xdep topology to decide
/// whether fast in-place QMD/param patching is eligible or full re-instantiate is required.
pub fn plan_graph_exec_update(
    old_node_count: u32,
    new_node_count: u32,
    old_edge_count: u32,
    new_edge_count: u32,
    old_edges: &[u32],
    new_edges: &[u32],
    old_aux: &[u8],
    new_aux: &[u8],
    aux_stride: usize,
    aux_kind_off: usize,
    aux_orig_kind_off: usize,
    old_node_stream: &[u8],
    new_node_stream: &[u8],
    old_node_max_xdep: &[i32],
    new_node_max_xdep: &[i32],
) -> GclGraphExecUpdatePlan {
    if old_node_count != new_node_count || old_edge_count != new_edge_count {
        return GclGraphExecUpdatePlan {
            update_result: GCL_GRAPH_UPDATE_TOPOLOGY_CHANGED,
            cuda_rc: GCL_CUDA_ERROR_GRAPH_EXEC_UPDATE_FAILURE,
            error_node_idx: u32::MAX,
            kernel_node_count: 0,
            aux_node_count: 0,
            fast_patch_eligible: 0,
            needs_reinstantiate: 1,
            _pad: [0; 2],
        };
    }

    if old_node_count > GCL_MAX_GRAPH_NODES || old_edge_count > GCL_MAX_GRAPH_EDGES {
        return GclGraphExecUpdatePlan {
            update_result: GCL_GRAPH_UPDATE_ERROR,
            cuda_rc: GCL_CUDA_ERROR_INVALID_VALUE,
            error_node_idx: u32::MAX,
            kernel_node_count: 0,
            aux_node_count: 0,
            fast_patch_eligible: 0,
            needs_reinstantiate: 1,
            _pad: [0; 2],
        };
    }

    let ec = old_edge_count as usize;
    if old_edges.len() < ec || new_edges.len() < ec {
        return GclGraphExecUpdatePlan {
            update_result: GCL_GRAPH_UPDATE_ERROR,
            cuda_rc: GCL_CUDA_ERROR_INVALID_VALUE,
            error_node_idx: u32::MAX,
            kernel_node_count: 0,
            aux_node_count: 0,
            fast_patch_eligible: 0,
            needs_reinstantiate: 1,
            _pad: [0; 2],
        };
    }

    let mut ei = 0usize;
    while ei < ec {
        if old_edges[ei] != new_edges[ei] {
            return GclGraphExecUpdatePlan {
                update_result: GCL_GRAPH_UPDATE_TOPOLOGY_CHANGED,
                cuda_rc: GCL_CUDA_ERROR_GRAPH_EXEC_UPDATE_FAILURE,
                error_node_idx: u32::MAX,
                kernel_node_count: 0,
                aux_node_count: 0,
                fast_patch_eligible: 0,
                needs_reinstantiate: 1,
                _pad: [0; 2],
            };
        }
        ei += 1;
    }

    let nc = old_node_count as usize;
    if nc == 0 {
        return GclGraphExecUpdatePlan {
            update_result: GCL_GRAPH_UPDATE_SUCCESS,
            cuda_rc: GCL_CUDA_SUCCESS,
            error_node_idx: u32::MAX,
            kernel_node_count: 0,
            aux_node_count: 0,
            fast_patch_eligible: 1,
            needs_reinstantiate: 0,
            _pad: [0; 2],
        };
    }

    let Some(req_aux_bytes) = nc.checked_mul(aux_stride) else {
        return GclGraphExecUpdatePlan {
            update_result: GCL_GRAPH_UPDATE_ERROR,
            cuda_rc: GCL_CUDA_ERROR_INVALID_VALUE,
            error_node_idx: u32::MAX,
            kernel_node_count: 0,
            aux_node_count: 0,
            fast_patch_eligible: 0,
            needs_reinstantiate: 1,
            _pad: [0; 2],
        };
    };
    if aux_stride == 0
        || aux_kind_off >= aux_stride
        || aux_orig_kind_off >= aux_stride
        || old_aux.len() < req_aux_bytes
        || new_aux.len() < req_aux_bytes
        || old_node_stream.len() < nc
        || new_node_stream.len() < nc
        || old_node_max_xdep.len() < nc
        || new_node_max_xdep.len() < nc
    {
        return GclGraphExecUpdatePlan {
            update_result: GCL_GRAPH_UPDATE_ERROR,
            cuda_rc: GCL_CUDA_ERROR_INVALID_VALUE,
            error_node_idx: u32::MAX,
            kernel_node_count: 0,
            aux_node_count: 0,
            fast_patch_eligible: 0,
            needs_reinstantiate: 1,
            _pad: [0; 2],
        };
    }

    let mut kernel_nodes = 0u32;
    let mut aux_nodes = 0u32;
    let mut has_unfused_aux = false;
    let mut i = 0usize;
    while i < nc {
        let base = i * aux_stride;
        let old_kind = old_aux[base + aux_kind_off];
        let old_orig_kind = old_aux[base + aux_orig_kind_off];
        let eff_old_kind = if old_orig_kind != 0 {
            old_orig_kind
        } else {
            old_kind
        };
        let new_kind = new_aux[base + aux_kind_off];
        if eff_old_kind != new_kind {
            return GclGraphExecUpdatePlan {
                update_result: GCL_GRAPH_UPDATE_NODE_TYPE_CHANGED,
                cuda_rc: GCL_CUDA_ERROR_GRAPH_EXEC_UPDATE_FAILURE,
                error_node_idx: i as u32,
                kernel_node_count: kernel_nodes,
                aux_node_count: aux_nodes,
                fast_patch_eligible: 0,
                needs_reinstantiate: 1,
                _pad: [0; 2],
            };
        }
        if old_node_stream[i] != new_node_stream[i]
            || old_node_max_xdep[i] != new_node_max_xdep[i]
        {
            return GclGraphExecUpdatePlan {
                update_result: GCL_GRAPH_UPDATE_TOPOLOGY_CHANGED,
                cuda_rc: GCL_CUDA_ERROR_GRAPH_EXEC_UPDATE_FAILURE,
                error_node_idx: i as u32,
                kernel_node_count: kernel_nodes,
                aux_node_count: aux_nodes,
                fast_patch_eligible: 0,
                needs_reinstantiate: 1,
                _pad: [0; 2],
            };
        }
        if new_kind == 0 {
            kernel_nodes += 1;
        } else {
            aux_nodes += 1;
            if old_orig_kind == 0 {
                has_unfused_aux = true;
            }
        }
        i += 1;
    }

    GclGraphExecUpdatePlan {
        update_result: GCL_GRAPH_UPDATE_SUCCESS,
        cuda_rc: GCL_CUDA_SUCCESS,
        error_node_idx: u32::MAX,
        kernel_node_count: kernel_nodes,
        aux_node_count: aux_nodes,
        fast_patch_eligible: if has_unfused_aux { 0 } else { 1 },
        needs_reinstantiate: 0,
        _pad: [0; 2],
    }
}

/// Returns `true` if `mode` is one of `GLOBAL` (0), `THREAD_LOCAL` (1), or `RELAXED` (2).
#[inline]
pub const fn is_valid_capture_mode(mode: i32) -> bool {
    mode == GCL_CAPTURE_MODE_GLOBAL
        || mode == GCL_CAPTURE_MODE_THREAD_LOCAL
        || mode == GCL_CAPTURE_MODE_RELAXED
}

/// Validates `cuStreamBeginCapture` / `cuStreamEndCapture` / `cuStreamIsCapturing`
/// mode transitions (`GLOBAL`, `THREAD_LOCAL`, `RELAXED`) and returns the CUDA status code
/// and resulting capture state.
#[inline]
pub const fn validate_capture_mode(
    op: u32,
    cur_state: u32,
    mode: i32,
    stream_matches_origin: bool,
    stream_is_captured: bool,
    has_graph_arg: bool,
) -> GclCaptureModePlan {
    match op {
        GCL_CAPTURE_OP_BEGIN => {
            if !is_valid_capture_mode(mode) {
                return GclCaptureModePlan {
                    cuda_rc: GCL_CUDA_ERROR_INVALID_VALUE,
                    next_state: cur_state,
                    capture_status: cur_state,
                    effective_mode: mode,
                };
            }
            if cur_state != GCL_CAPTURE_STATUS_NONE {
                return GclCaptureModePlan {
                    cuda_rc: GCL_CUDA_ERROR_STREAM_CAPTURE_UNSUPPORTED,
                    next_state: cur_state,
                    capture_status: cur_state,
                    effective_mode: mode,
                };
            }
            GclCaptureModePlan {
                cuda_rc: GCL_CUDA_SUCCESS,
                next_state: GCL_CAPTURE_STATUS_ACTIVE,
                capture_status: GCL_CAPTURE_STATUS_ACTIVE,
                effective_mode: mode,
            }
        }
        GCL_CAPTURE_OP_END => {
            if !has_graph_arg || cur_state == GCL_CAPTURE_STATUS_NONE {
                return GclCaptureModePlan {
                    cuda_rc: GCL_CUDA_ERROR_INVALID_VALUE,
                    next_state: cur_state,
                    capture_status: cur_state,
                    effective_mode: mode,
                };
            }
            if !stream_matches_origin {
                return GclCaptureModePlan {
                    cuda_rc: GCL_CUDA_ERROR_STREAM_CAPTURE_UNMATCHED,
                    next_state: cur_state,
                    capture_status: cur_state,
                    effective_mode: mode,
                };
            }
            if cur_state == GCL_CAPTURE_STATUS_INVALIDATED {
                return GclCaptureModePlan {
                    cuda_rc: GCL_CUDA_ERROR_STREAM_CAPTURE_INVALIDATED,
                    next_state: GCL_CAPTURE_STATUS_NONE,
                    capture_status: GCL_CAPTURE_STATUS_INVALIDATED,
                    effective_mode: mode,
                };
            }
            GclCaptureModePlan {
                cuda_rc: GCL_CUDA_SUCCESS,
                next_state: GCL_CAPTURE_STATUS_NONE,
                capture_status: GCL_CAPTURE_STATUS_NONE,
                effective_mode: mode,
            }
        }
        GCL_CAPTURE_OP_QUERY => {
            let status = if !stream_is_captured || cur_state == GCL_CAPTURE_STATUS_NONE {
                GCL_CAPTURE_STATUS_NONE
            } else if cur_state == GCL_CAPTURE_STATUS_INVALIDATED {
                GCL_CAPTURE_STATUS_INVALIDATED
            } else {
                GCL_CAPTURE_STATUS_ACTIVE
            };
            GclCaptureModePlan {
                cuda_rc: GCL_CUDA_SUCCESS,
                next_state: cur_state,
                capture_status: status,
                effective_mode: mode,
            }
        }
        _ => GclCaptureModePlan {
            cuda_rc: GCL_CUDA_ERROR_INVALID_VALUE,
            next_state: cur_state,
            capture_status: cur_state,
            effective_mode: mode,
        },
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

    fn make_aux_bytes(entries: &[(u8, u8)]) -> [u8; 64] {
        // 4-byte stride: [kind, uc, flags, orig_kind]
        let mut buf = [0u8; 64];
        for (i, &(k, ok)) in entries.iter().enumerate() {
            buf[i * 4] = k;
            buf[i * 4 + 3] = ok;
        }
        buf
    }

    #[test]
    fn exec_update_plan_topology_match_and_fast_patch_eligibility() {
        let edges = [0x0000_0001u32, 0x0001_0002u32];
        let old_aux = make_aux_bytes(&[(0, 0), (0, 0), (0, 0)]);
        let new_aux = make_aux_bytes(&[(0, 0), (0, 0), (0, 0)]);
        let streams = [0u8, 0, 1];
        let xdeps = [-1i32, -1, 0];

        // Pure kernel graph with identical topology: fast in-place QMD patch eligible
        let p = plan_graph_exec_update(
            3, 3, 2, 2, &edges, &edges, &old_aux, &new_aux, 4, 0, 3, &streams, &streams, &xdeps, &xdeps,
        );
        assert_eq!(p.update_result, GCL_GRAPH_UPDATE_SUCCESS);
        assert_eq!(p.cuda_rc, GCL_CUDA_SUCCESS);
        assert_eq!(p.error_node_idx, u32::MAX);
        assert_eq!(p.kernel_node_count, 3);
        assert_eq!(p.aux_node_count, 0);
        assert_eq!(p.fast_patch_eligible, 1);
        assert_eq!(p.needs_reinstantiate, 0);

        // Fused aux node (old kind=0, orig_kind=1) matching new kind=1 stays fast-patch eligible
        let fused_old = make_aux_bytes(&[(0, 0), (0, 1)]);
        let fused_new = make_aux_bytes(&[(0, 0), (1, 0)]);
        let pf = plan_graph_exec_update(
            2, 2, 0, 0, &[], &[], &fused_old, &fused_new, 4, 0, 3, &streams[..2], &streams[..2], &xdeps[..2], &xdeps[..2],
        );
        assert_eq!(pf.update_result, GCL_GRAPH_UPDATE_SUCCESS);
        assert_eq!(pf.kernel_node_count, 1);
        assert_eq!(pf.aux_node_count, 1);
        assert_eq!(pf.fast_patch_eligible, 1);
        assert_eq!(pf.needs_reinstantiate, 0);

        // Unfused aux node (old kind=3, orig_kind=0) succeeds update but not pure fast-QMD patch
        let aux_old = make_aux_bytes(&[(0, 0), (3, 0)]);
        let aux_new = make_aux_bytes(&[(0, 0), (3, 0)]);
        let pa = plan_graph_exec_update(
            2, 2, 0, 0, &[], &[], &aux_old, &aux_new, 4, 0, 3, &streams[..2], &streams[..2], &xdeps[..2], &xdeps[..2],
        );
        assert_eq!(pa.update_result, GCL_GRAPH_UPDATE_SUCCESS);
        assert_eq!(pa.fast_patch_eligible, 0);
        assert_eq!(pa.needs_reinstantiate, 0);

        // Empty graph match
        let pe = plan_graph_exec_update(
            0, 0, 0, 0, &[], &[], &[], &[], 4, 0, 3, &[], &[], &[], &[],
        );
        assert_eq!(pe.update_result, GCL_GRAPH_UPDATE_SUCCESS);
        assert_eq!(pe.fast_patch_eligible, 1);
        assert_eq!(pe.needs_reinstantiate, 0);
    }

    #[test]
    fn exec_update_plan_count_edge_and_stream_mismatches() {
        let edges_a = [0x0000_0001u32, 0x0001_0002u32];
        let edges_b = [0x0000_0001u32, 0x0000_0002u32];
        let aux = make_aux_bytes(&[(0, 0), (0, 0), (0, 0)]);
        let s_a = [0u8, 0, 1];
        let s_b = [0u8, 1, 1];
        let x_a = [-1i32, -1, 0];
        let x_b = [-1i32, -1, 1];

        // Node count mismatch -> TOPOLOGY_CHANGED, needs_reinstantiate=1
        let nc = plan_graph_exec_update(
            3, 4, 2, 2, &edges_a, &edges_a, &aux, &aux, 4, 0, 3, &s_a, &s_a, &x_a, &x_a,
        );
        assert_eq!(nc.update_result, GCL_GRAPH_UPDATE_TOPOLOGY_CHANGED);
        assert_eq!(nc.cuda_rc, GCL_CUDA_ERROR_GRAPH_EXEC_UPDATE_FAILURE);
        assert_eq!(nc.error_node_idx, u32::MAX);
        assert_eq!(nc.fast_patch_eligible, 0);
        assert_eq!(nc.needs_reinstantiate, 1);

        // Edge count mismatch -> TOPOLOGY_CHANGED
        let ec = plan_graph_exec_update(
            3, 3, 2, 1, &edges_a, &edges_a, &aux, &aux, 4, 0, 3, &s_a, &s_a, &x_a, &x_a,
        );
        assert_eq!(ec.update_result, GCL_GRAPH_UPDATE_TOPOLOGY_CHANGED);
        assert_eq!(ec.cuda_rc, GCL_CUDA_ERROR_GRAPH_EXEC_UPDATE_FAILURE);
        assert_eq!(ec.needs_reinstantiate, 1);

        // Edge content mismatch -> TOPOLOGY_CHANGED
        let ed = plan_graph_exec_update(
            3, 3, 2, 2, &edges_a, &edges_b, &aux, &aux, 4, 0, 3, &s_a, &s_a, &x_a, &x_a,
        );
        assert_eq!(ed.update_result, GCL_GRAPH_UPDATE_TOPOLOGY_CHANGED);
        assert_eq!(ed.error_node_idx, u32::MAX);
        assert_eq!(ed.needs_reinstantiate, 1);

        // Stream assignment mismatch at node 1 -> TOPOLOGY_CHANGED with error_node_idx=1
        let sm = plan_graph_exec_update(
            3, 3, 2, 2, &edges_a, &edges_a, &aux, &aux, 4, 0, 3, &s_a, &s_b, &x_a, &x_a,
        );
        assert_eq!(sm.update_result, GCL_GRAPH_UPDATE_TOPOLOGY_CHANGED);
        assert_eq!(sm.error_node_idx, 1);
        assert_eq!(sm.needs_reinstantiate, 1);

        // Cross-stream dependency mismatch at node 2 -> TOPOLOGY_CHANGED with error_node_idx=2
        let xm = plan_graph_exec_update(
            3, 3, 2, 2, &edges_a, &edges_a, &aux, &aux, 4, 0, 3, &s_a, &s_a, &x_a, &x_b,
        );
        assert_eq!(xm.update_result, GCL_GRAPH_UPDATE_TOPOLOGY_CHANGED);
        assert_eq!(xm.error_node_idx, 2);
        assert_eq!(xm.needs_reinstantiate, 1);
    }

    #[test]
    fn exec_update_plan_aux_kind_mismatch_and_bounds() {
        let old_aux = make_aux_bytes(&[(0, 0), (3, 0), (0, 0)]);
        let new_aux = make_aux_bytes(&[(0, 0), (2, 0), (0, 0)]);
        let streams = [0u8, 0, 0];
        let xdeps = [-1i32, -1, -1];

        // Aux kind mismatch at node 1 -> NODE_TYPE_CHANGED with error_node_idx=1
        let km = plan_graph_exec_update(
            3, 3, 0, 0, &[], &[], &old_aux, &new_aux, 4, 0, 3, &streams, &streams, &xdeps, &xdeps,
        );
        assert_eq!(km.update_result, GCL_GRAPH_UPDATE_NODE_TYPE_CHANGED);
        assert_eq!(km.cuda_rc, GCL_CUDA_ERROR_GRAPH_EXEC_UPDATE_FAILURE);
        assert_eq!(km.error_node_idx, 1);
        assert_eq!(km.fast_patch_eligible, 0);
        assert_eq!(km.needs_reinstantiate, 1);

        // Fused aux node (orig_kind=1) vs kernel (kind=0) -> NODE_TYPE_CHANGED
        let fused_old = make_aux_bytes(&[(0, 1)]);
        let kern_new = make_aux_bytes(&[(0, 0)]);
        let fm = plan_graph_exec_update(
            1, 1, 0, 0, &[], &[], &fused_old, &kern_new, 4, 0, 3, &streams[..1], &streams[..1], &xdeps[..1], &xdeps[..1],
        );
        assert_eq!(fm.update_result, GCL_GRAPH_UPDATE_NODE_TYPE_CHANGED);
        assert_eq!(fm.error_node_idx, 0);

        // Node count exceeding GCL_MAX_GRAPH_NODES -> UPDATE_ERROR / INVALID_VALUE
        let ovf = plan_graph_exec_update(
            GCL_MAX_GRAPH_NODES + 1,
            GCL_MAX_GRAPH_NODES + 1,
            0,
            0,
            &[],
            &[],
            &[],
            &[],
            4,
            0,
            3,
            &[],
            &[],
            &[],
            &[],
        );
        assert_eq!(ovf.update_result, GCL_GRAPH_UPDATE_ERROR);
        assert_eq!(ovf.cuda_rc, GCL_CUDA_ERROR_INVALID_VALUE);
        assert_eq!(ovf.needs_reinstantiate, 1);
    }

    #[test]
    fn capture_mode_state_machine_transitions() {
        // Begin capture accepts GLOBAL(0), THREAD_LOCAL(1), RELAXED(2)
        for mode in [
            GCL_CAPTURE_MODE_GLOBAL,
            GCL_CAPTURE_MODE_THREAD_LOCAL,
            GCL_CAPTURE_MODE_RELAXED,
        ] {
            let b = validate_capture_mode(
                GCL_CAPTURE_OP_BEGIN,
                GCL_CAPTURE_STATUS_NONE,
                mode,
                true,
                false,
                true,
            );
            assert_eq!(b.cuda_rc, GCL_CUDA_SUCCESS);
            assert_eq!(b.next_state, GCL_CAPTURE_STATUS_ACTIVE);
            assert_eq!(b.capture_status, GCL_CAPTURE_STATUS_ACTIVE);
            assert_eq!(b.effective_mode, mode);
        }

        // Invalid mode rejected with INVALID_VALUE
        for bad_mode in [-1, 3, 99] {
            let b = validate_capture_mode(
                GCL_CAPTURE_OP_BEGIN,
                GCL_CAPTURE_STATUS_NONE,
                bad_mode,
                true,
                false,
                true,
            );
            assert_eq!(b.cuda_rc, GCL_CUDA_ERROR_INVALID_VALUE);
            assert_eq!(b.next_state, GCL_CAPTURE_STATUS_NONE);
        }

        // Double begin while ACTIVE -> STREAM_CAPTURE_UNSUPPORTED (900)
        let dup = validate_capture_mode(
            GCL_CAPTURE_OP_BEGIN,
            GCL_CAPTURE_STATUS_ACTIVE,
            GCL_CAPTURE_MODE_GLOBAL,
            true,
            true,
            true,
        );
        assert_eq!(dup.cuda_rc, GCL_CUDA_ERROR_STREAM_CAPTURE_UNSUPPORTED);
        assert_eq!(dup.next_state, GCL_CAPTURE_STATUS_ACTIVE);

        // Query: not capturing -> NONE; captured & ACTIVE -> ACTIVE; INVALIDATED -> INVALIDATED
        let q0 = validate_capture_mode(
            GCL_CAPTURE_OP_QUERY,
            GCL_CAPTURE_STATUS_NONE,
            0,
            false,
            false,
            false,
        );
        assert_eq!(q0.cuda_rc, GCL_CUDA_SUCCESS);
        assert_eq!(q0.capture_status, GCL_CAPTURE_STATUS_NONE);

        let q1 = validate_capture_mode(
            GCL_CAPTURE_OP_QUERY,
            GCL_CAPTURE_STATUS_ACTIVE,
            0,
            false,
            true,
            false,
        );
        assert_eq!(q1.cuda_rc, GCL_CUDA_SUCCESS);
        assert_eq!(q1.capture_status, GCL_CAPTURE_STATUS_ACTIVE);

        let q_other = validate_capture_mode(
            GCL_CAPTURE_OP_QUERY,
            GCL_CAPTURE_STATUS_ACTIVE,
            0,
            false,
            false,
            false,
        );
        assert_eq!(q_other.cuda_rc, GCL_CUDA_SUCCESS);
        assert_eq!(q_other.capture_status, GCL_CAPTURE_STATUS_NONE);

        let q_inv = validate_capture_mode(
            GCL_CAPTURE_OP_QUERY,
            GCL_CAPTURE_STATUS_INVALIDATED,
            0,
            false,
            true,
            false,
        );
        assert_eq!(q_inv.cuda_rc, GCL_CUDA_SUCCESS);
        assert_eq!(q_inv.capture_status, GCL_CAPTURE_STATUS_INVALIDATED);

        // End capture: null graph or not capturing -> INVALID_VALUE
        let e_null = validate_capture_mode(
            GCL_CAPTURE_OP_END,
            GCL_CAPTURE_STATUS_ACTIVE,
            0,
            true,
            true,
            false,
        );
        assert_eq!(e_null.cuda_rc, GCL_CUDA_ERROR_INVALID_VALUE);

        let e_idle = validate_capture_mode(
            GCL_CAPTURE_OP_END,
            GCL_CAPTURE_STATUS_NONE,
            0,
            true,
            false,
            true,
        );
        assert_eq!(e_idle.cuda_rc, GCL_CUDA_ERROR_INVALID_VALUE);

        // End capture on wrong stream -> STREAM_CAPTURE_UNMATCHED (903)
        let e_wrong = validate_capture_mode(
            GCL_CAPTURE_OP_END,
            GCL_CAPTURE_STATUS_ACTIVE,
            0,
            false,
            true,
            true,
        );
        assert_eq!(e_wrong.cuda_rc, GCL_CUDA_ERROR_STREAM_CAPTURE_UNMATCHED);

        // End capture when INVALIDATED -> STREAM_CAPTURE_INVALIDATED (901), resets to NONE
        let e_inv = validate_capture_mode(
            GCL_CAPTURE_OP_END,
            GCL_CAPTURE_STATUS_INVALIDATED,
            0,
            true,
            true,
            true,
        );
        assert_eq!(e_inv.cuda_rc, GCL_CUDA_ERROR_STREAM_CAPTURE_INVALIDATED);
        assert_eq!(e_inv.next_state, GCL_CAPTURE_STATUS_NONE);

        // End capture happy path -> CUDA_SUCCESS, resets to NONE
        let e_ok = validate_capture_mode(
            GCL_CAPTURE_OP_END,
            GCL_CAPTURE_STATUS_ACTIVE,
            0,
            true,
            true,
            true,
        );
        assert_eq!(e_ok.cuda_rc, GCL_CUDA_SUCCESS);
        assert_eq!(e_ok.next_state, GCL_CAPTURE_STATUS_NONE);

        // Unknown op -> INVALID_VALUE
        let bad_op = validate_capture_mode(99, GCL_CAPTURE_STATUS_NONE, 0, false, false, false);
        assert_eq!(bad_op.cuda_rc, GCL_CUDA_ERROR_INVALID_VALUE);
    }
}
