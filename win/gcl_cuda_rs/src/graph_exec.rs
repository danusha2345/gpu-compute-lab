//! Pure `no_std` CUDA Graph instantiation & launch planning (`cuGraphInstantiate` / `cuGraphLaunch_impl`).
//!
//! Mirrors the algorithmic planning paths in `win/gcl_kmdf/gcl_nvcuda.c` (~L8320–9450):
//! 1. Graph action classification & instantiation/launch-path planning (`VRAM_GRAPH`,
//!    `UM_GRAPH_RING`, `K9_DAG`, `HOST_REPLAY`).
//! 2. Deterministic level-order Kahn topological sort with cycle & invalid-edge rejection.
//! 3. Host-replay batch-run coalescing across `GCL_MAX_BATCH`, `ext_cb`, event/wait barriers,
//!    disabled nodes, VRAM segments, and device/stream boundaries.

pub const GCL_MAX_GRAPH_NODES: usize = 4096;
pub const GCL_EDGE_LIMIT: usize = 4 * GCL_MAX_GRAPH_NODES;
pub const GCL_MAX_BATCH: u32 = 64;
pub const GCL_MAX_VRAM_SEG_NODES: u32 = 2048;

// `gcl_graph_aux.kind` constants matching `gcl_nvcuda.c`
pub const GRAPH_KIND_KERNEL: u8 = 0;
pub const GRAPH_KIND_D2D: u8 = 1;
pub const GRAPH_KIND_D2H: u8 = 2;
pub const GRAPH_KIND_H2D: u8 = 3;
pub const GRAPH_KIND_MEMSET_D8: u8 = 4;
pub const GRAPH_KIND_HOST_FUNC: u8 = 5;
pub const GRAPH_KIND_EMPTY: u8 = 6;
pub const GRAPH_KIND_MEMSET_D16: u8 = 7;
pub const GRAPH_KIND_MEMSET_D32: u8 = 8;
pub const GRAPH_KIND_EVENT_RECORD: u8 = 9;
pub const GRAPH_KIND_EVENT_WAIT: u8 = 10;
pub const GRAPH_KIND_CHILD_GRAPH: u8 = 11;
pub const GRAPH_KIND_MEM_ALLOC: u8 = 12;
pub const GRAPH_KIND_MEM_FREE: u8 = 13;
pub const GRAPH_KIND_MEMCPY_2D: u8 = 14;
pub const GRAPH_KIND_PEER: u8 = 15;
pub const GRAPH_KIND_BATCH_MEM_OP: u8 = 16;
pub const GRAPH_KIND_PEER_3D: u8 = 17;
pub const GRAPH_KIND_COND: u8 = 18;
pub const GRAPH_KIND_EXT_CB_KERNEL: u8 = 19;

// Coarse action classes
pub const ACTION_CLASS_KERNEL: u32 = 0;
pub const ACTION_CLASS_EXT_CB_KERNEL: u32 = 1;
pub const ACTION_CLASS_MEM: u32 = 2;
pub const ACTION_CLASS_PEER: u32 = 3;
pub const ACTION_CLASS_EVENT: u32 = 4;
pub const ACTION_CLASS_HOST: u32 = 5;
pub const ACTION_CLASS_COND: u32 = 6;
pub const ACTION_CLASS_CHILD_GRAPH: u32 = 7;
pub const ACTION_CLASS_NOOP: u32 = 8;
pub const ACTION_CLASS_UNKNOWN: u32 = 9;

// Launch path selection outcomes
pub const LAUNCH_PATH_HOST_REPLAY: u32 = 0;
pub const LAUNCH_PATH_VRAM_GRAPH: u32 = 1;
pub const LAUNCH_PATH_UM_GRAPH_RING: u32 = 2;
pub const LAUNCH_PATH_K9_DAG: u32 = 3;

// `GraphInstPlanIn.flags`
pub const GRAPH_INST_HW_READY: u32 = 1 << 0;
pub const GRAPH_INST_NO_VRAM_GRAPH: u32 = 1 << 1;
pub const GRAPH_INST_EXPLICIT_ORDER: u32 = 1 << 2;
pub const GRAPH_INST_NO_DAG: u32 = 1 << 3;
pub const GRAPH_INST_NO_GRAPH_READ: u32 = 1 << 4;
pub const GRAPH_INST_NO_PEER_BAR1: u32 = 1 << 5;

// `GraphLaunchPathIn.flags`
pub const GRAPH_LP_NO_VRAM_GRAPH: u32 = 1 << 0;
pub const GRAPH_LP_NO_UM_GRAPH: u32 = 1 << 1;
pub const GRAPH_LP_NO_K9_COALESCE: u32 = 1 << 2;
pub const GRAPH_LP_UM_READY: u32 = 1 << 3;
pub const GRAPH_LP_UM_HANDLES_OK: u32 = 1 << 4;
pub const GRAPH_LP_HAS_EXT_CB: u32 = 1 << 5;
pub const GRAPH_LP_HAS_HOST_CB: u32 = 1 << 6;
pub const GRAPH_LP_HAS_PEER: u32 = 1 << 7;
pub const GRAPH_LP_HAS_COND: u32 = 1 << 8;

// Topological sort status codes
pub const TOPO_OK: u32 = 0;
pub const TOPO_ERR_CYCLE: u32 = 1;
pub const TOPO_ERR_INVALID_EDGE: u32 = 2;
pub const TOPO_ERR_CAPACITY: u32 = 3;

// Host-replay run execution modes
pub const REPLAY_MODE_SKIP: u32 = 0;
pub const REPLAY_MODE_AUX: u32 = 1;
pub const REPLAY_MODE_VRAM_SEG: u32 = 2;
pub const REPLAY_MODE_FAST_SINGLE: u32 = 3;
pub const REPLAY_MODE_BATCH_SYNC: u32 = 4;
pub const REPLAY_MODE_BATCH_ASYNC_TAIL: u32 = 5;
pub const REPLAY_MODE_UM_SINGLE: u32 = 6;

// Flags for `plan_host_replay_run_ex`
pub const REPLAY_FLG_RESPECT_STREAM: u32 = 1 << 0;
pub const REPLAY_FLG_UM_RING_READY: u32 = 1 << 1;
pub const REPLAY_FLG_NO_UM_GPFIFO: u32 = 1 << 2;
pub const REPLAY_FLG_INK_WATCH: u32 = 1 << 3;

// Host-replay coalescing stop reasons
pub const STOP_NONE: u32 = 0;
pub const STOP_MAX_BATCH: u32 = 1;
pub const STOP_DISABLED: u32 = 2;
pub const STOP_VRAM_SEG: u32 = 3;
pub const STOP_EXT_CB: u32 = 4;
pub const STOP_EVENT_BARRIER: u32 = 5;
pub const STOP_AUX_NODE: u32 = 6;
pub const STOP_STREAM_OR_DEV: u32 = 7;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GraphActionSummary {
    pub n_kernels: u32,
    pub n_ext_cb: u32,
    pub n_mem: u32,
    pub n_peer: u32,
    pub n_event: u32,
    pub n_host: u32,
    pub n_cond: u32,
    pub n_other: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GraphInstPlanIn {
    pub node_count: u32,
    pub dev: i32,
    pub ndevs: i32,
    pub flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GraphInstPlanOut {
    pub build_vram_segments: u32,
    pub try_fuse_tail_read: u32,
    pub allow_dag_schedule: u32,
    pub allow_peer_bar1_fuse: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GraphLaunchPathIn {
    pub n_actions: u32,
    pub seg_handle: u32,
    pub seg_start_qmd_va: u64,
    pub seg_dag_push_va: u64,
    pub seg_dag_push_words: u32,
    pub um_push_bytes: u32,
    pub flags: u32,
    pub pad: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GraphLaunchPathOut {
    pub path: u32,
    pub is_um_dag: u32,
    pub gr_ring_cap: u32,
    pub gr_ring_pg: u32,
    pub max_k9: u32,
    pub pad: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GraphTopoResult {
    pub status: u32,
    pub sorted_count: u32,
    pub num_levels: u32,
    pub edge_count: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GraphNodeMeta {
    pub kind: u8,
    pub disabled: u8,
    pub stream_idx: u8,
    pub dev_idx: u8,
    pub seg_handle: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GraphReplayRunPlan {
    pub run_len: u32,
    pub exec_mode: u32,
    pub async_tail: u32,
    pub action_class: u32,
    pub stop_reason: u32,
    pub pad: u32,
}

const _: () = {
    assert!(core::mem::size_of::<GraphActionSummary>() == 32);
    assert!(core::mem::size_of::<GraphInstPlanIn>() == 16);
    assert!(core::mem::size_of::<GraphInstPlanOut>() == 16);
    assert!(core::mem::size_of::<GraphLaunchPathIn>() == 40);
    assert!(core::mem::size_of::<GraphLaunchPathOut>() == 24);
    assert!(core::mem::size_of::<GraphTopoResult>() == 16);
    assert!(core::mem::size_of::<GraphNodeMeta>() == 8);
    assert!(core::mem::size_of::<GraphReplayRunPlan>() == 24);
};

/// Classifies a single `gcl_graph_aux.kind` byte into its coarse action class.
#[inline]
pub const fn classify_graph_action(kind: u8) -> u32 {
    match kind {
        GRAPH_KIND_KERNEL => ACTION_CLASS_KERNEL,
        GRAPH_KIND_EXT_CB_KERNEL => ACTION_CLASS_EXT_CB_KERNEL,
        GRAPH_KIND_D2D
        | GRAPH_KIND_D2H
        | GRAPH_KIND_H2D
        | GRAPH_KIND_MEMSET_D8
        | GRAPH_KIND_MEMSET_D16
        | GRAPH_KIND_MEMSET_D32
        | GRAPH_KIND_MEMCPY_2D
        | GRAPH_KIND_BATCH_MEM_OP => ACTION_CLASS_MEM,
        GRAPH_KIND_PEER | GRAPH_KIND_PEER_3D => ACTION_CLASS_PEER,
        GRAPH_KIND_EVENT_RECORD | GRAPH_KIND_EVENT_WAIT => ACTION_CLASS_EVENT,
        GRAPH_KIND_HOST_FUNC => ACTION_CLASS_HOST,
        GRAPH_KIND_COND => ACTION_CLASS_COND,
        GRAPH_KIND_CHILD_GRAPH => ACTION_CLASS_CHILD_GRAPH,
        GRAPH_KIND_EMPTY | GRAPH_KIND_MEM_ALLOC | GRAPH_KIND_MEM_FREE => ACTION_CLASS_NOOP,
        _ => ACTION_CLASS_UNKNOWN,
    }
}

/// Summarizes an array of `gcl_graph_aux.kind` values into action-class counts.
pub fn summarize_graph_actions(kinds: &[u8]) -> GraphActionSummary {
    let mut s = GraphActionSummary::default();
    for &k in kinds {
        match classify_graph_action(k) {
            ACTION_CLASS_KERNEL => s.n_kernels += 1,
            ACTION_CLASS_EXT_CB_KERNEL => s.n_ext_cb += 1,
            ACTION_CLASS_MEM => s.n_mem += 1,
            ACTION_CLASS_PEER => s.n_peer += 1,
            ACTION_CLASS_EVENT => s.n_event += 1,
            ACTION_CLASS_HOST => s.n_host += 1,
            ACTION_CLASS_COND => s.n_cond += 1,
            _ => s.n_other += 1,
        }
    }
    s
}

/// Plans `cuGraphInstantiate` lowering passes (VRAM segment build, tail-read fusion,
/// multi-stream DAG scheduling, and BAR1 peer fusion). Matches `gcl_nvcuda.c` bit-for-bit.
#[inline]
pub const fn plan_graph_instantiate(inp: &GraphInstPlanIn) -> GraphInstPlanOut {
    let hw_ready = (inp.flags & GRAPH_INST_HW_READY) != 0;
    let no_vram_graph = (inp.flags & GRAPH_INST_NO_VRAM_GRAPH) != 0;
    let explicit_order = (inp.flags & GRAPH_INST_EXPLICIT_ORDER) != 0;
    let no_dag = (inp.flags & GRAPH_INST_NO_DAG) != 0;
    let no_graph_read = (inp.flags & GRAPH_INST_NO_GRAPH_READ) != 0;
    let no_peer_bar1 = (inp.flags & GRAPH_INST_NO_PEER_BAR1) != 0;

    let build = !no_vram_graph
        && inp.node_count >= 2
        && inp.dev >= 0
        && inp.dev < inp.ndevs
        && hw_ready;

    if !build {
        return GraphInstPlanOut {
            build_vram_segments: 0,
            try_fuse_tail_read: 0,
            allow_dag_schedule: 0,
            allow_peer_bar1_fuse: 0,
        };
    }

    GraphInstPlanOut {
        build_vram_segments: 1,
        try_fuse_tail_read: if inp.node_count <= GCL_MAX_VRAM_SEG_NODES && !no_graph_read {
            1
        } else {
            0
        },
        allow_dag_schedule: if !explicit_order && !no_dag { 1 } else { 0 },
        allow_peer_bar1_fuse: if !no_peer_bar1 { 1 } else { 0 },
    }
}

/// Plans the execution path for a graph segment or graph launch in `cuGraphLaunch_impl`:
/// chooses among `LAUNCH_PATH_HOST_REPLAY`, `LAUNCH_PATH_VRAM_GRAPH`,
/// `LAUNCH_PATH_UM_GRAPH_RING`, and `LAUNCH_PATH_K9_DAG`.
#[inline]
pub const fn plan_graph_launch_path(inp: &GraphLaunchPathIn) -> GraphLaunchPathOut {
    let no_vram_graph = (inp.flags & GRAPH_LP_NO_VRAM_GRAPH) != 0;
    let no_um_graph = (inp.flags & GRAPH_LP_NO_UM_GRAPH) != 0;
    let no_k9_coalesce = (inp.flags & GRAPH_LP_NO_K9_COALESCE) != 0;
    let um_ready = (inp.flags & GRAPH_LP_UM_READY) != 0;
    let um_handles_ok = (inp.flags & GRAPH_LP_UM_HANDLES_OK) != 0;
    let force_host_replay = (inp.flags
        & (GRAPH_LP_HAS_EXT_CB | GRAPH_LP_HAS_HOST_CB | GRAPH_LP_HAS_PEER | GRAPH_LP_HAS_COND))
        != 0;

    let is_um_dag = inp.seg_dag_push_va != 0 && inp.seg_dag_push_words > 0;

    if no_vram_graph || force_host_replay || inp.n_actions < 2 || inp.seg_handle == 0 {
        return GraphLaunchPathOut {
            path: LAUNCH_PATH_HOST_REPLAY,
            is_um_dag: if is_um_dag { 1 } else { 0 },
            gr_ring_cap: 0,
            gr_ring_pg: 0,
            max_k9: 0,
            pad: 0,
        };
    }

    let um_eligible = !no_um_graph
        && um_ready
        && um_handles_ok
        && inp.um_push_bytes >= 24 * 4096
        && (inp.seg_start_qmd_va != 0 || is_um_dag);

    if !um_eligible {
        return GraphLaunchPathOut {
            path: LAUNCH_PATH_VRAM_GRAPH,
            is_um_dag: if is_um_dag { 1 } else { 0 },
            gr_ring_cap: 0,
            gr_ring_pg: 0,
            max_k9: 0,
            pad: 0,
        };
    }

    let gr_ring_cap = if inp.um_push_bytes >= 32 * 4096 {
        256
    } else {
        32
    };
    let gr_ring_pg = if gr_ring_cap == 256 { 24 } else { 23 };

    if is_um_dag && !no_k9_coalesce {
        let max_k9 = if gr_ring_cap >= 128 { 64 } else { 8 };
        GraphLaunchPathOut {
            path: LAUNCH_PATH_K9_DAG,
            is_um_dag: 1,
            gr_ring_cap,
            gr_ring_pg,
            max_k9,
            pad: 0,
        }
    } else {
        GraphLaunchPathOut {
            path: LAUNCH_PATH_UM_GRAPH_RING,
            is_um_dag: if is_um_dag { 1 } else { 0 },
            gr_ring_cap,
            gr_ring_pg,
            max_k9: 0,
            pad: 0,
        }
    }
}

fn sort_u32_in_place(a: &mut [u32]) {
    let n = a.len();
    let mut gap = n / 2;
    while gap > 0 {
        for i in gap..n {
            let tmp = a[i];
            let mut j = i;
            while j >= gap && a[j - gap] > tmp {
                a[j] = a[j - gap];
                j -= gap;
            }
            a[j] = tmp;
        }
        gap /= 2;
    }
}

/// Deterministic level-order Kahn topological sort for packed `(dst << 16) | src` edges.
///
/// - Writes the canonical sorted node order into `out_order[..node_count]`.
/// - Optionally writes each node's DAG level (0-based depth) into `out_levels[..node_count]`.
/// - Rejects cycles (`TOPO_ERR_CYCLE`), out-of-range node indices (`TOPO_ERR_INVALID_EDGE`),
///   and capacity overflows (`TOPO_ERR_CAPACITY`) cleanly without panicking.
pub fn topo_sort_graph(
    node_count: u32,
    edges: &[u32],
    out_order: &mut [u32],
    mut out_levels: Option<&mut [u32]>,
) -> GraphTopoResult {
    let n = node_count as usize;
    let e_cnt = edges.len();
    if n == 0 {
        if e_cnt == 0 {
            return GraphTopoResult {
                status: TOPO_OK,
                sorted_count: 0,
                num_levels: 0,
                edge_count: 0,
            };
        }
        return GraphTopoResult {
            status: TOPO_ERR_INVALID_EDGE,
            sorted_count: 0,
            num_levels: 0,
            edge_count: e_cnt as u32,
        };
    }
    if n > GCL_MAX_GRAPH_NODES
        || e_cnt > GCL_EDGE_LIMIT
        || out_order.len() < n
        || out_levels.as_deref().is_some_and(|lv| lv.len() < n)
    {
        return GraphTopoResult {
            status: TOPO_ERR_CAPACITY,
            sorted_count: 0,
            num_levels: 0,
            edge_count: e_cnt as u32,
        };
    }

    let mut indeg = [0u16; GCL_MAX_GRAPH_NODES];
    let mut outdeg = [0u16; GCL_MAX_GRAPH_NODES];

    for &e in edges {
        let src = (e & 0xFFFF) as usize;
        let dst = (e >> 16) as usize;
        if src >= n || dst >= n {
            return GraphTopoResult {
                status: TOPO_ERR_INVALID_EDGE,
                sorted_count: 0,
                num_levels: 0,
                edge_count: e_cnt as u32,
            };
        }
        if src == dst {
            return GraphTopoResult {
                status: TOPO_ERR_CYCLE,
                sorted_count: 0,
                num_levels: 0,
                edge_count: e_cnt as u32,
            };
        }
        indeg[dst] += 1;
        outdeg[src] += 1;
    }

    let mut offsets = [0u16; GCL_MAX_GRAPH_NODES + 1];
    for i in 0..n {
        offsets[i + 1] = offsets[i] + outdeg[i];
    }
    let mut cursor = [0u16; GCL_MAX_GRAPH_NODES];
    cursor[..n].copy_from_slice(&offsets[..n]);

    let mut adj = [0u16; GCL_EDGE_LIMIT];
    for &e in edges {
        let src = (e & 0xFFFF) as usize;
        let dst = (e >> 16) as usize;
        let pos = cursor[src] as usize;
        adj[pos] = dst as u16;
        cursor[src] += 1;
    }

    let mut q_head = 0usize;
    let mut q_tail = 0usize;
    for u in 0..n {
        if indeg[u] == 0 {
            out_order[q_tail] = u as u32;
            if let Some(lvls) = out_levels.as_deref_mut() {
                lvls[u] = 0;
            }
            q_tail += 1;
        }
    }

    let mut num_levels = 0u32;
    while q_head < q_tail {
        let level_end = q_tail;
        let cur_level = num_levels;
        num_levels += 1;
        let next_start = level_end;
        while q_head < level_end {
            let u = out_order[q_head] as usize;
            q_head += 1;
            let start = offsets[u] as usize;
            let end = offsets[u + 1] as usize;
            for &v16 in &adj[start..end] {
                let v = v16 as usize;
                indeg[v] -= 1;
                if indeg[v] == 0 {
                    out_order[q_tail] = v as u32;
                    if let Some(lvls) = out_levels.as_deref_mut() {
                        lvls[v] = cur_level + 1;
                    }
                    q_tail += 1;
                }
            }
        }
        if q_tail > next_start + 1 {
            sort_u32_in_place(&mut out_order[next_start..q_tail]);
        }
    }

    if q_tail != n {
        return GraphTopoResult {
            status: TOPO_ERR_CYCLE,
            sorted_count: q_tail as u32,
            num_levels,
            edge_count: e_cnt as u32,
        };
    }

    GraphTopoResult {
        status: TOPO_OK,
        sorted_count: n as u32,
        num_levels,
        edge_count: e_cnt as u32,
    }
}

/// Plans one host-replay launch run starting at `window[0]` (which corresponds to graph index
/// `window_off` out of `total_count`).
///
/// Coalesces contiguous compatible kernel nodes (`kind == 0`, `!disabled`, `seg_handle == 0`)
/// up to `min(max_batch, GCL_MAX_BATCH)`, stopping at device boundaries, optional stream
/// boundaries, `ext_cb` (`kind == 19`), event/wait barriers (`kind == 9/10`), other aux nodes,
/// disabled nodes, or prebuilt VRAM segments.
pub fn plan_host_replay_run(
    window: &[GraphNodeMeta],
    window_off: u32,
    total_count: u32,
    max_batch: u32,
    respect_stream_boundary: bool,
) -> GraphReplayRunPlan {
    let flags = if respect_stream_boundary {
        REPLAY_FLG_RESPECT_STREAM
    } else {
        0
    };
    plan_host_replay_run_ex(window, window_off, total_count, max_batch, flags)
}

/// Extended host-replay run planner that also decides whether a 1-node kernel run
/// can be routed through the non-blocking zero-syscall UM GPFIFO ring (`REPLAY_MODE_UM_SINGLE`)
/// instead of blocking `IOCTL_GCL6_LAUNCH_FAST` / `IOCTL_GCL6_LAUNCH_BATCH`.
pub fn plan_host_replay_run_ex(
    window: &[GraphNodeMeta],
    window_off: u32,
    total_count: u32,
    max_batch: u32,
    flags: u32,
) -> GraphReplayRunPlan {
    let respect_stream_boundary = (flags & REPLAY_FLG_RESPECT_STREAM) != 0;
    let um_single_ok = (flags & REPLAY_FLG_UM_RING_READY) != 0
        && (flags & REPLAY_FLG_NO_UM_GPFIFO) == 0
        && (flags & REPLAY_FLG_INK_WATCH) == 0;
    if window.is_empty() || window_off >= total_count {
        return GraphReplayRunPlan::default();
    }
    let first = window[0];
    let action_class = classify_graph_action(first.kind);
    if first.disabled != 0 {
        return GraphReplayRunPlan {
            run_len: 0,
            exec_mode: REPLAY_MODE_SKIP,
            async_tail: 0,
            action_class,
            stop_reason: STOP_DISABLED,
            pad: 0,
        };
    }
    if first.kind != GRAPH_KIND_KERNEL {
        let stop_reason = match first.kind {
            GRAPH_KIND_EXT_CB_KERNEL => STOP_EXT_CB,
            GRAPH_KIND_EVENT_RECORD | GRAPH_KIND_EVENT_WAIT => STOP_EVENT_BARRIER,
            _ => STOP_AUX_NODE,
        };
        return GraphReplayRunPlan {
            run_len: 0,
            exec_mode: REPLAY_MODE_AUX,
            async_tail: 0,
            action_class,
            stop_reason,
            pad: 0,
        };
    }
    if first.seg_handle != 0 {
        return GraphReplayRunPlan {
            run_len: 0,
            exec_mode: REPLAY_MODE_VRAM_SEG,
            async_tail: 0,
            action_class,
            stop_reason: STOP_VRAM_SEG,
            pad: 0,
        };
    }

    let cap = if max_batch == 0 || max_batch > GCL_MAX_BATCH {
        GCL_MAX_BATCH
    } else {
        max_batch
    } as usize;
    let rem_total = (total_count - window_off) as usize;
    let limit = window.len().min(rem_total);
    let mut chunk = 0usize;
    let mut stop_reason = STOP_NONE;

    while chunk < limit {
        if chunk >= cap {
            stop_reason = STOP_MAX_BATCH;
            break;
        }
        let cur = window[chunk];
        if cur.disabled != 0 {
            stop_reason = STOP_DISABLED;
            break;
        }
        if cur.seg_handle != 0 {
            stop_reason = STOP_VRAM_SEG;
            break;
        }
        if cur.kind != GRAPH_KIND_KERNEL {
            stop_reason = match cur.kind {
                GRAPH_KIND_EXT_CB_KERNEL => STOP_EXT_CB,
                GRAPH_KIND_EVENT_RECORD | GRAPH_KIND_EVENT_WAIT => STOP_EVENT_BARRIER,
                _ => STOP_AUX_NODE,
            };
            break;
        }
        if chunk > 0
            && (cur.dev_idx != first.dev_idx
                || (respect_stream_boundary && cur.stream_idx != first.stream_idx))
        {
            stop_reason = STOP_STREAM_OR_DEV;
            break;
        }
        chunk += 1;
    }

    if stop_reason == STOP_NONE && chunk == cap && window_off + (chunk as u32) < total_count {
        stop_reason = STOP_MAX_BATCH;
    }

    let async_tail = if window_off + (chunk as u32) == total_count {
        1u32
    } else {
        0u32
    };
    let exec_mode = if chunk == 1 && um_single_ok {
        REPLAY_MODE_UM_SINGLE
    } else if async_tail != 0 {
        REPLAY_MODE_BATCH_ASYNC_TAIL
    } else if chunk == 1 {
        REPLAY_MODE_FAST_SINGLE
    } else {
        REPLAY_MODE_BATCH_SYNC
    };

    GraphReplayRunPlan {
        run_len: chunk as u32,
        exec_mode,
        async_tail,
        action_class,
        stop_reason,
        pad: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_classification_and_summary_cover_all_kinds() {
        assert_eq!(classify_graph_action(GRAPH_KIND_KERNEL), ACTION_CLASS_KERNEL);
        assert_eq!(
            classify_graph_action(GRAPH_KIND_EXT_CB_KERNEL),
            ACTION_CLASS_EXT_CB_KERNEL
        );
        assert_eq!(classify_graph_action(GRAPH_KIND_D2D), ACTION_CLASS_MEM);
        assert_eq!(classify_graph_action(GRAPH_KIND_MEMCPY_2D), ACTION_CLASS_MEM);
        assert_eq!(classify_graph_action(GRAPH_KIND_PEER), ACTION_CLASS_PEER);
        assert_eq!(classify_graph_action(GRAPH_KIND_PEER_3D), ACTION_CLASS_PEER);
        assert_eq!(classify_graph_action(GRAPH_KIND_EVENT_RECORD), ACTION_CLASS_EVENT);
        assert_eq!(classify_graph_action(GRAPH_KIND_EVENT_WAIT), ACTION_CLASS_EVENT);
        assert_eq!(classify_graph_action(GRAPH_KIND_HOST_FUNC), ACTION_CLASS_HOST);
        assert_eq!(classify_graph_action(GRAPH_KIND_COND), ACTION_CLASS_COND);
        assert_eq!(classify_graph_action(GRAPH_KIND_CHILD_GRAPH), ACTION_CLASS_CHILD_GRAPH);
        assert_eq!(classify_graph_action(GRAPH_KIND_EMPTY), ACTION_CLASS_NOOP);
        assert_eq!(classify_graph_action(255), ACTION_CLASS_UNKNOWN);

        let kinds = [
            GRAPH_KIND_KERNEL,
            GRAPH_KIND_KERNEL,
            GRAPH_KIND_EXT_CB_KERNEL,
            GRAPH_KIND_H2D,
            GRAPH_KIND_PEER,
            GRAPH_KIND_EVENT_RECORD,
            GRAPH_KIND_HOST_FUNC,
            GRAPH_KIND_COND,
            GRAPH_KIND_EMPTY,
        ];
        let s = summarize_graph_actions(&kinds);
        assert_eq!(s.n_kernels, 2);
        assert_eq!(s.n_ext_cb, 1);
        assert_eq!(s.n_mem, 1);
        assert_eq!(s.n_peer, 1);
        assert_eq!(s.n_event, 1);
        assert_eq!(s.n_host, 1);
        assert_eq!(s.n_cond, 1);
        assert_eq!(s.n_other, 1);
    }

    #[test]
    fn instantiate_planner_matrix() {
        let base = GraphInstPlanIn {
            node_count: 16,
            dev: 0,
            ndevs: 2,
            flags: GRAPH_INST_HW_READY,
        };
        let out = plan_graph_instantiate(&base);
        assert_eq!(out.build_vram_segments, 1);
        assert_eq!(out.try_fuse_tail_read, 1);
        assert_eq!(out.allow_dag_schedule, 1);
        assert_eq!(out.allow_peer_bar1_fuse, 1);

        // Single node or no_vram_graph or bad dev -> no VRAM segments
        let mut one = base;
        one.node_count = 1;
        assert_eq!(plan_graph_instantiate(&one).build_vram_segments, 0);

        let mut no_vram = base;
        no_vram.flags |= GRAPH_INST_NO_VRAM_GRAPH;
        assert_eq!(plan_graph_instantiate(&no_vram).build_vram_segments, 0);

        let mut bad_dev = base;
        bad_dev.dev = 2;
        assert_eq!(plan_graph_instantiate(&bad_dev).build_vram_segments, 0);

        // Large graph (>2048 nodes) disables tail-read fusion; explicit_order disables DAG
        let mut big = base;
        big.node_count = 3000;
        big.flags |= GRAPH_INST_EXPLICIT_ORDER | GRAPH_INST_NO_PEER_BAR1;
        let out_big = plan_graph_instantiate(&big);
        assert_eq!(out_big.build_vram_segments, 1);
        assert_eq!(out_big.try_fuse_tail_read, 0);
        assert_eq!(out_big.allow_dag_schedule, 0);
        assert_eq!(out_big.allow_peer_bar1_fuse, 0);
    }

    #[test]
    fn launch_path_selection_matrix() {
        let base_um = GraphLaunchPathIn {
            n_actions: 10,
            seg_handle: 7,
            seg_start_qmd_va: 0x80_4100_0000,
            seg_dag_push_va: 0,
            seg_dag_push_words: 0,
            um_push_bytes: 32 * 4096,
            flags: GRAPH_LP_UM_READY | GRAPH_LP_UM_HANDLES_OK,
            pad: 0,
        };

        // 1. Linear UM graph ring (256-slot ring, page 24)
        let r1 = plan_graph_launch_path(&base_um);
        assert_eq!(r1.path, LAUNCH_PATH_UM_GRAPH_RING);
        assert_eq!(r1.is_um_dag, 0);
        assert_eq!(r1.gr_ring_cap, 256);
        assert_eq!(r1.gr_ring_pg, 24);
        assert_eq!(r1.max_k9, 0);

        // 2. K9 DAG coalescing on UM-DAG segment (64 max_k9 for 256-slot ring)
        let mut dag = base_um;
        dag.seg_start_qmd_va = 0;
        dag.seg_dag_push_va = 0x80_4200_0000;
        dag.seg_dag_push_words = 128;
        let r2 = plan_graph_launch_path(&dag);
        assert_eq!(r2.path, LAUNCH_PATH_K9_DAG);
        assert_eq!(r2.is_um_dag, 1);
        assert_eq!(r2.max_k9, 64);

        // 3. Smaller UM push buffer (24 pages -> 32-slot ring, page 23, max_k9 = 8)
        let mut small_um = dag;
        small_um.um_push_bytes = 24 * 4096;
        let r3 = plan_graph_launch_path(&small_um);
        assert_eq!(r3.path, LAUNCH_PATH_K9_DAG);
        assert_eq!(r3.gr_ring_cap, 32);
        assert_eq!(r3.gr_ring_pg, 23);
        assert_eq!(r3.max_k9, 8);

        // 4. NO_K9_COALESCE downgrades K9_DAG -> UM_GRAPH_RING
        let mut no_k9 = dag;
        no_k9.flags |= GRAPH_LP_NO_K9_COALESCE;
        assert_eq!(plan_graph_launch_path(&no_k9).path, LAUNCH_PATH_UM_GRAPH_RING);

        // 5. NO_UM_GRAPH or insufficient push_bytes -> VRAM_GRAPH IOCTL
        let mut no_um = dag;
        no_um.flags |= GRAPH_LP_NO_UM_GRAPH;
        assert_eq!(plan_graph_launch_path(&no_um).path, LAUNCH_PATH_VRAM_GRAPH);
        let mut tiny_um = dag;
        tiny_um.um_push_bytes = 23 * 4096;
        assert_eq!(plan_graph_launch_path(&tiny_um).path, LAUNCH_PATH_VRAM_GRAPH);

        // 6. ext_cb / host_cb / peer / cond / no_vram_graph / seg_handle==0 -> HOST_REPLAY
        for &flag in &[
            GRAPH_LP_HAS_EXT_CB,
            GRAPH_LP_HAS_HOST_CB,
            GRAPH_LP_HAS_PEER,
            GRAPH_LP_HAS_COND,
            GRAPH_LP_NO_VRAM_GRAPH,
        ] {
            let mut f = dag;
            f.flags |= flag;
            assert_eq!(plan_graph_launch_path(&f).path, LAUNCH_PATH_HOST_REPLAY);
        }
        let mut no_seg = dag;
        no_seg.seg_handle = 0;
        assert_eq!(plan_graph_launch_path(&no_seg).path, LAUNCH_PATH_HOST_REPLAY);
    }

    #[test]
    fn topo_sort_diamond_dag_is_deterministic_level_order() {
        // Diamond + extra root:
        // 0 -> 2, 0 -> 1, 1 -> 3, 2 -> 3, 4 -> 3
        // Edges intentionally shuffled!
        let edges = [
            (3u32 << 16) | 2,
            (1u32 << 16) | 0,
            (3u32 << 16) | 4,
            (2u32 << 16) | 0,
            (3u32 << 16) | 1,
        ];
        let mut order = [0u32; 5];
        let mut levels = [0u32; 5];
        let res = topo_sort_graph(5, &edges, &mut order, Some(&mut levels));
        assert_eq!(res.status, TOPO_OK);
        assert_eq!(res.sorted_count, 5);
        assert_eq!(res.num_levels, 3);
        assert_eq!(res.edge_count, 5);
        // Level 0: [0, 4], Level 1: [1, 2], Level 2: [3]
        assert_eq!(order, [0, 4, 1, 2, 3]);
        assert_eq!(levels, [0, 1, 1, 2, 0]);
    }

    #[test]
    fn topo_sort_rejects_cycles_self_loops_and_invalid_edges() {
        let mut order = [0u32; 4];

        // 3-node cycle: 0 -> 1 -> 2 -> 0
        let cyc = [(1u32 << 16) | 0, (2u32 << 16) | 1, (0u32 << 16) | 2];
        let r_cyc = topo_sort_graph(3, &cyc, &mut order, None);
        assert_eq!(r_cyc.status, TOPO_ERR_CYCLE);
        assert_eq!(r_cyc.sorted_count, 0);

        // Partial cycle: 0 -> 1, 1 -> 2 -> 1
        let pcyc = [(1u32 << 16) | 0, (2u32 << 16) | 1, (1u32 << 16) | 2];
        let r_pcyc = topo_sort_graph(3, &pcyc, &mut order, None);
        assert_eq!(r_pcyc.status, TOPO_ERR_CYCLE);
        assert_eq!(r_pcyc.sorted_count, 1);

        // Self-loop: 1 -> 1
        let sloop = [(1u32 << 16) | 1];
        assert_eq!(topo_sort_graph(2, &sloop, &mut order, None).status, TOPO_ERR_CYCLE);

        // Out-of-range node index
        let bad = [(5u32 << 16) | 0];
        assert_eq!(
            topo_sort_graph(3, &bad, &mut order, None).status,
            TOPO_ERR_INVALID_EDGE
        );

        // Empty graph OK, empty graph with edge rejected
        assert_eq!(topo_sort_graph(0, &[], &mut [], None).status, TOPO_OK);
        assert_eq!(
            topo_sort_graph(0, &bad, &mut [], None).status,
            TOPO_ERR_INVALID_EDGE
        );

        // Output buffer too small
        let mut small = [0u32; 2];
        assert_eq!(
            topo_sort_graph(3, &[], &mut small, None).status,
            TOPO_ERR_CAPACITY
        );
    }

    #[test]
    fn replay_run_coalescing_respects_barriers_ext_cb_streams_and_async_tail() {
        let k = |s: u8, d: u8| GraphNodeMeta {
            kind: GRAPH_KIND_KERNEL,
            disabled: 0,
            stream_idx: s,
            dev_idx: d,
            seg_handle: 0,
        };
        let aux = |kind: u8| GraphNodeMeta {
            kind,
            disabled: 0,
            stream_idx: 0,
            dev_idx: 0,
            seg_handle: 0,
        };

        // Case 1: Single kernel followed by event barrier -> FAST_SINGLE, STOP_EVENT_BARRIER
        let w1 = [k(0, 0), aux(GRAPH_KIND_EVENT_RECORD), k(0, 0)];
        let p1 = plan_host_replay_run(&w1, 0, 3, 64, false);
        assert_eq!(p1.run_len, 1);
        assert_eq!(p1.exec_mode, REPLAY_MODE_FAST_SINGLE);
        assert_eq!(p1.async_tail, 0);
        assert_eq!(p1.stop_reason, STOP_EVENT_BARRIER);

        // Case 2: Two kernels followed by ext_cb -> BATCH_SYNC, STOP_EXT_CB
        let w2 = [k(0, 0), k(0, 0), aux(GRAPH_KIND_EXT_CB_KERNEL), k(0, 0)];
        let p2 = plan_host_replay_run(&w2, 0, 4, 64, false);
        assert_eq!(p2.run_len, 2);
        assert_eq!(p2.exec_mode, REPLAY_MODE_BATCH_SYNC);
        assert_eq!(p2.stop_reason, STOP_EXT_CB);

        // Case 3: Single kernel at graph tail -> BATCH_ASYNC_TAIL (never FAST_SINGLE!)
        let w3 = [k(0, 0)];
        let p3 = plan_host_replay_run(&w3, 5, 6, 64, false);
        assert_eq!(p3.run_len, 1);
        assert_eq!(p3.exec_mode, REPLAY_MODE_BATCH_ASYNC_TAIL);
        assert_eq!(p3.async_tail, 1);
        assert_eq!(p3.stop_reason, STOP_NONE);

        // Case 4: Stream boundary respected when enabled, merged when disabled
        let w4 = [k(0, 0), k(0, 0), k(1, 0), k(1, 0)];
        let p4_split = plan_host_replay_run(&w4, 0, 4, 64, true);
        assert_eq!(p4_split.run_len, 2);
        assert_eq!(p4_split.stop_reason, STOP_STREAM_OR_DEV);
        let p4_merge = plan_host_replay_run(&w4, 0, 4, 64, false);
        assert_eq!(p4_merge.run_len, 4);
        assert_eq!(p4_merge.exec_mode, REPLAY_MODE_BATCH_ASYNC_TAIL);

        // Case 5: Device boundary ALWAYS splits even if respect_stream_boundary=false
        let w5 = [k(0, 0), k(0, 1)];
        let p5 = plan_host_replay_run(&w5, 0, 2, 64, false);
        assert_eq!(p5.run_len, 1);
        assert_eq!(p5.stop_reason, STOP_STREAM_OR_DEV);

        // Case 6: Respects GCL_MAX_BATCH cap
        let w6 = [k(0, 0); 80];
        let p6 = plan_host_replay_run(&w6, 0, 80, 128, false);
        assert_eq!(p6.run_len, GCL_MAX_BATCH);
        assert_eq!(p6.exec_mode, REPLAY_MODE_BATCH_SYNC);
        assert_eq!(p6.stop_reason, STOP_MAX_BATCH);

        // Case 7: Starting on disabled, aux, or VRAM segment returns run_len=0
        let mut dis = k(0, 0);
        dis.disabled = 1;
        assert_eq!(plan_host_replay_run(&[dis], 0, 1, 64, false).exec_mode, REPLAY_MODE_SKIP);
        assert_eq!(
            plan_host_replay_run(&[aux(GRAPH_KIND_HOST_FUNC)], 0, 1, 64, false).exec_mode,
            REPLAY_MODE_AUX
        );
        let mut seg = k(0, 0);
        seg.seg_handle = 42;
        assert_eq!(plan_host_replay_run(&[seg], 0, 1, 64, false).exec_mode, REPLAY_MODE_VRAM_SEG);
    }

    #[test]
    fn topo_sort_deep_chain_and_duplicate_edges() {
        // Chain 0 -> 1 -> 2 -> 3 with duplicate edge (0 -> 1) and shortcut (0 -> 3)
        let edges = [
            (1u32 << 16) | 0,
            (1u32 << 16) | 0,
            (2u32 << 16) | 1,
            (3u32 << 16) | 2,
            (3u32 << 16) | 0,
        ];
        let mut order = [0u32; 4];
        let mut levels = [0u32; 4];
        let res = topo_sort_graph(4, &edges, &mut order, Some(&mut levels));
        assert_eq!(res.status, TOPO_OK);
        assert_eq!(res.sorted_count, 4);
        assert_eq!(res.num_levels, 4);
        assert_eq!(order, [0, 1, 2, 3]);
        assert_eq!(levels, [0, 1, 2, 3]);
    }

    #[test]
    fn replay_run_ex_routes_single_kernel_to_um_ring_when_eligible() {
        let k = GraphNodeMeta {
            kind: GRAPH_KIND_KERNEL,
            disabled: 0,
            stream_idx: 0,
            dev_idx: 0,
            seg_handle: 0,
        };
        let aux = GraphNodeMeta {
            kind: GRAPH_KIND_H2D,
            disabled: 0,
            stream_idx: 0,
            dev_idx: 0,
            seg_handle: 0,
        };

        // 1-node kernel followed by aux with UM ring ready -> UM_SINGLE (zero-syscall async)
        let mid_win = [k, aux, k];
        let p_um = plan_host_replay_run_ex(&mid_win, 0, 3, 64, REPLAY_FLG_UM_RING_READY);
        assert_eq!(p_um.run_len, 1);
        assert_eq!(p_um.exec_mode, REPLAY_MODE_UM_SINGLE);
        assert_eq!(p_um.async_tail, 0);
        assert_eq!(p_um.stop_reason, STOP_AUX_NODE);

        // 1-node kernel at graph tail with UM ring ready -> UM_SINGLE with async_tail=1
        let tail_win = [k];
        let p_tail = plan_host_replay_run_ex(&tail_win, 2, 3, 64, REPLAY_FLG_UM_RING_READY);
        assert_eq!(p_tail.run_len, 1);
        assert_eq!(p_tail.exec_mode, REPLAY_MODE_UM_SINGLE);
        assert_eq!(p_tail.async_tail, 1);

        // Blocked by NO_UM_GPFIFO or INK_WATCH or !UM_RING_READY -> exact fallback
        for &blk_flags in &[
            0u32,
            REPLAY_FLG_UM_RING_READY | REPLAY_FLG_NO_UM_GPFIFO,
            REPLAY_FLG_UM_RING_READY | REPLAY_FLG_INK_WATCH,
        ] {
            let p_mid_fb = plan_host_replay_run_ex(&mid_win, 0, 3, 64, blk_flags);
            assert_eq!(p_mid_fb.exec_mode, REPLAY_MODE_FAST_SINGLE);
            let p_tail_fb = plan_host_replay_run_ex(&tail_win, 2, 3, 64, blk_flags);
            assert_eq!(p_tail_fb.exec_mode, REPLAY_MODE_BATCH_ASYNC_TAIL);
        }

        // Multi-node run (>=2 kernels) still uses batch modes even with UM_RING_READY
        let multi_win = [k, k, aux];
        let p_multi = plan_host_replay_run_ex(&multi_win, 0, 3, 64, REPLAY_FLG_UM_RING_READY);
        assert_eq!(p_multi.run_len, 2);
        assert_eq!(p_multi.exec_mode, REPLAY_MODE_BATCH_SYNC);
    }
}
