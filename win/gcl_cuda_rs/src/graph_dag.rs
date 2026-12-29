//! Pure `no_std` `GCL6_DAG_*` descriptor codec and multi-stream wave scheduler.
//!
//! Matches `gcl6_uapi.h` lines 71-85 and `gcl_nvcuda.c` lines 7275-7398 bit-for-bit.

pub const GCL6_DAG_NEXT_MASK: u64 = 0xFFFF;
pub const GCL6_DAG_NEXT_NONE: u64 = 0xFFFF;
pub const GCL6_DAG_SEM_SHIFT: u32 = 16;
pub const GCL6_DAG_SEM_MASK: u64 = 0x1F;
pub const GCL6_DAG_BANK_BIT: u64 = 1u64 << 21;
pub const GCL6_DAG_NBRANCH_SHIFT: u32 = 22;
pub const GCL6_DAG_NBRANCH_MASK: u64 = 0xF;
pub const GCL6_DAG_FLAG_VALID: u64 = 1u64 << 31;
pub const GCL6_DAG_FLAG_HEAD: u64 = 1u64 << 32;
pub const GCL6_DAG_FLAG_TAIL_SEM: u64 = 1u64 << 33;
pub const GCL6_DAG_FLAG_WAVE_JOIN: u64 = 1u64 << 34;
pub const GCL6_DAG_FLAG_DEP_DECR: u64 = 1u64 << 35;
pub const GCL6_DAG_DEP_CNT_SHIFT: u32 = 36;
pub const GCL6_DAG_DEP_CNT_MASK: u64 = 0xFF;

pub const GCL6_DAG_KNOWN_FLAGS: u64 = GCL6_DAG_FLAG_VALID
    | GCL6_DAG_FLAG_HEAD
    | GCL6_DAG_FLAG_TAIL_SEM
    | GCL6_DAG_FLAG_WAVE_JOIN
    | GCL6_DAG_FLAG_DEP_DECR;

pub const GCL6_DAG_ALLOWED_MASK: u64 = GCL6_DAG_NEXT_MASK
    | (GCL6_DAG_SEM_MASK << GCL6_DAG_SEM_SHIFT)
    | GCL6_DAG_BANK_BIT
    | (GCL6_DAG_NBRANCH_MASK << GCL6_DAG_NBRANCH_SHIFT)
    | GCL6_DAG_KNOWN_FLAGS
    | (GCL6_DAG_DEP_CNT_MASK << GCL6_DAG_DEP_CNT_SHIFT);

pub const GCL6_DAG_RESERVED_MASK: u64 = !GCL6_DAG_ALLOWED_MASK;

pub const GCL6_DAG_MAX_SEM_SLOTS: u8 = 16;
pub const GCL6_DAG_MAX_STREAMS_PER_WAVE: usize = 8;
pub const GCL6_DAG_MAX_STREAMS: usize = 32;
pub const GCL6_DAG_MAX_RUN: usize = 2048;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DagNodeDesc {
    pub next: u16,
    pub sem_slot: u8,
    pub bank_bit: u8,
    pub nbranch: u8,
    pub dep_cnt: u8,
    pub valid: u8,
    pub head: u8,
    pub tail_sem: u8,
    pub wave_join: u8,
    pub dep_decr: u8,
    pub _pad: u8,
}

impl DagNodeDesc {
    /// Returns an empty valid descriptor with `next = GCL6_DAG_NEXT_NONE`.
    #[inline]
    pub const fn new_valid() -> Self {
        Self {
            next: GCL6_DAG_NEXT_NONE as u16,
            sem_slot: 0,
            bank_bit: 0,
            nbranch: 0,
            dep_cnt: 0,
            valid: 1,
            head: 0,
            tail_sem: 0,
            wave_join: 0,
            dep_decr: 0,
            _pad: 0,
        }
    }
}

/// Validates field ranges and semantic invariants of a decoded `DagNodeDesc`.
#[inline]
pub const fn validate_dag_desc(d: &DagNodeDesc) -> bool {
    if d.valid == 0 {
        return false;
    }
    if d.sem_slot >= GCL6_DAG_MAX_SEM_SLOTS {
        return false;
    }
    if d.bank_bit > 1 {
        return false;
    }
    if d.nbranch as u64 > GCL6_DAG_NBRANCH_MASK {
        return false;
    }
    if d.tail_sem > 1 || d.head > 1 || d.wave_join > 1 || d.dep_decr > 1 || d.valid > 1 {
        return false;
    }
    if d.tail_sem != 0 && d.dep_decr != 0 {
        return false;
    }
    if d.wave_join != 0 && d.nbranch == 0 {
        return false;
    }
    if d.dep_decr != 0 && d.next as u64 == GCL6_DAG_NEXT_NONE {
        return false;
    }
    true
}

/// Packs a `DagNodeDesc` into the 64-bit `GCL6_LAUNCH_EX.rep[3]` wire format.
/// Returns `None` if any field exceeds its bitfield width or `sem_slot >= 16`.
#[inline]
pub const fn pack_dag_desc(d: &DagNodeDesc) -> Option<u64> {
    if d.sem_slot >= GCL6_DAG_MAX_SEM_SLOTS
        || d.bank_bit > 1
        || (d.nbranch as u64) > GCL6_DAG_NBRANCH_MASK
        || d.valid > 1
        || d.head > 1
        || d.tail_sem > 1
        || d.wave_join > 1
        || d.dep_decr > 1
    {
        return None;
    }
    let mut raw = d.next as u64;
    raw |= (d.sem_slot as u64) << GCL6_DAG_SEM_SHIFT;
    if d.bank_bit != 0 {
        raw |= GCL6_DAG_BANK_BIT;
    }
    raw |= (d.nbranch as u64) << GCL6_DAG_NBRANCH_SHIFT;
    if d.valid != 0 {
        raw |= GCL6_DAG_FLAG_VALID;
    }
    if d.head != 0 {
        raw |= GCL6_DAG_FLAG_HEAD;
    }
    if d.tail_sem != 0 {
        raw |= GCL6_DAG_FLAG_TAIL_SEM;
    }
    if d.wave_join != 0 {
        raw |= GCL6_DAG_FLAG_WAVE_JOIN;
    }
    if d.dep_decr != 0 {
        raw |= GCL6_DAG_FLAG_DEP_DECR;
    }
    raw |= (d.dep_cnt as u64) << GCL6_DAG_DEP_CNT_SHIFT;
    Some(raw)
}

/// Unpacks a raw 64-bit `GCL6_DAG_*` descriptor. Rejects non-zero reserved bits.
#[inline]
pub const fn unpack_dag_desc(raw: u64) -> Option<DagNodeDesc> {
    if (raw & GCL6_DAG_RESERVED_MASK) != 0 {
        return None;
    }
    Some(DagNodeDesc {
        next: (raw & GCL6_DAG_NEXT_MASK) as u16,
        sem_slot: ((raw >> GCL6_DAG_SEM_SHIFT) & GCL6_DAG_SEM_MASK) as u8,
        bank_bit: ((raw & GCL6_DAG_BANK_BIT) != 0) as u8,
        nbranch: ((raw >> GCL6_DAG_NBRANCH_SHIFT) & GCL6_DAG_NBRANCH_MASK) as u8,
        dep_cnt: ((raw >> GCL6_DAG_DEP_CNT_SHIFT) & GCL6_DAG_DEP_CNT_MASK) as u8,
        valid: ((raw & GCL6_DAG_FLAG_VALID) != 0) as u8,
        head: ((raw & GCL6_DAG_FLAG_HEAD) != 0) as u8,
        tail_sem: ((raw & GCL6_DAG_FLAG_TAIL_SEM) != 0) as u8,
        wave_join: ((raw & GCL6_DAG_FLAG_WAVE_JOIN) != 0) as u8,
        dep_decr: ((raw & GCL6_DAG_FLAG_DEP_DECR) != 0) as u8,
        _pad: 0,
    })
}

/// Validates a raw 64-bit descriptor against reserved-bit and semantic rules.
#[inline]
pub const fn validate_dag_raw(raw: u64) -> bool {
    match unpack_dag_desc(raw) {
        Some(d) => validate_dag_desc(&d),
        None => false,
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DagScheduleStats {
    pub scheduled: u32,
    pub streams: u32,
    pub waves: u32,
    pub heads: u32,
    pub joins: u32,
    pub fused_1_to_1: u32,
    pub fused_n_to_1: u32,
    pub nb1: u32,
    pub nb2: u32,
    pub nb3p: u32,
}

const _: () = {
    assert!(core::mem::size_of::<DagNodeDesc>() == 12);
    assert!(core::mem::size_of::<DagScheduleStats>() == 40);
};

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

/// Atomically validates and applies an edge addition (`remove == false`) or removal (`remove == true`)
/// over a sorted `edges[..*edge_count]` array of packed `(dst << 16) | src` values (`gcl_edit_edges`).
///
/// Rejects duplicate entries in `delta`, missing edges on removal, existing edges on addition,
/// or insufficient capacity in `edges`, without mutating `edges[..*edge_count]`.
pub fn edit_sorted_edges(
    edges: &mut [u32],
    edge_count: &mut u32,
    delta: &mut [u32],
    remove: bool,
) -> bool {
    let cnt = *edge_count as usize;
    let n = delta.len();
    if cnt > edges.len() {
        return false;
    }
    if n == 0 {
        return true;
    }
    if remove {
        if n > cnt {
            return false;
        }
    } else if cnt.checked_add(n).is_none_or(|tot| tot > edges.len()) {
        return false;
    }

    sort_u32_in_place(delta);
    for i in 0..n {
        if i > 0 && delta[i] == delta[i - 1] {
            return false;
        }
        let present = edges[..cnt].binary_search(&delta[i]).is_ok();
        if present != remove {
            return false;
        }
    }

    if remove {
        let mut w = 0usize;
        let mut j = 0usize;
        for i in 0..cnt {
            if j < n && edges[i] == delta[j] {
                j += 1;
            } else {
                edges[w] = edges[i];
                w += 1;
            }
        }
        *edge_count = w as u32;
    } else {
        let new_cnt = cnt + n;
        let mut ie = cnt;
        let mut id = n;
        let mut out = new_cnt;
        while id > 0 {
            out -= 1;
            if ie > 0 && edges[ie - 1] > delta[id - 1] {
                ie -= 1;
                edges[out] = edges[ie];
            } else {
                id -= 1;
                edges[out] = delta[id];
            }
        }
        *edge_count = new_cnt as u32;
    }
    true
}

pub const GCL_GNODE_MAGIC: u32 = 0x474E_4F44;

/// Mirrors `gcl_gnode_ref` in `gcl_nvcuda.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GclRsGraphNodeRef {
    pub magic: u32,
    pub idx: u32,
    pub graph: usize,
}

/// Validates that `handle` lies inside `refs_base[0..node_count]` at an exact
/// `GclRsGraphNodeRef` stride boundary, returning the node slot index without
/// dereferencing `handle`.
#[inline]
pub const fn check_node_ref_slot(
    graph: usize,
    refs_base: usize,
    node_count: u32,
    handle: usize,
) -> Option<u32> {
    if graph == 0 || refs_base == 0 || handle < refs_base {
        return None;
    }
    let stride = core::mem::size_of::<GclRsGraphNodeRef>();
    let delta = handle - refs_base;
    if delta % stride != 0 {
        return None;
    }
    let slot = delta / stride;
    if slot >= node_count as usize {
        return None;
    }
    Some(slot as u32)
}

/// Validates the fields of a `GclRsGraphNodeRef` against the expected owning
/// graph pointer and slot index.
#[inline]
pub const fn validate_node_ref_fields(
    expected_graph: usize,
    expected_idx: u32,
    r: &GclRsGraphNodeRef,
) -> bool {
    r.magic == GCL_GNODE_MAGIC && r.graph == expected_graph && r.idx == expected_idx
}

/// Validates a graph node handle against `refs[0..node_count]` and returns its
/// slot index if valid.
#[inline]
pub fn validate_node_ref(
    graph: usize,
    refs: &[GclRsGraphNodeRef],
    node_count: u32,
    handle: usize,
) -> Option<u32> {
    let count = if (node_count as usize) <= refs.len() {
        node_count
    } else {
        refs.len() as u32
    };
    let slot = check_node_ref_slot(graph, refs.as_ptr() as usize, count, handle)?;
    if validate_node_ref_fields(graph, slot, &refs[slot as usize]) {
        Some(slot)
    } else {
        None
    }
}

/// Atomically validates, deduplicates, and inserts `delta` into sorted `edges[..*edge_count]`.
#[inline]
pub fn add_sorted_edges(edges: &mut [u32], edge_count: &mut u32, delta: &mut [u32]) -> bool {
    edit_sorted_edges(edges, edge_count, delta, false)
}

/// Atomically validates and removes `delta` from sorted `edges[..*edge_count]`.
#[inline]
pub fn remove_sorted_edges(edges: &mut [u32], edge_count: &mut u32, delta: &mut [u32]) -> bool {
    edit_sorted_edges(edges, edge_count, delta, true)
}

/// Pure `no_std` port of the multi-stream wave DAG scheduler in `gcl_nvcuda.c:7278-7398`.
///
/// Writes packed `GCL6_DAG_*` descriptors into `out_descs[..run]`. Returns `None` if slice
/// lengths mismatch or `run > GCL6_DAG_MAX_RUN`. If `run < 2` or fewer than 2 distinct streams
/// exist, returns `Some(DagScheduleStats::default())` without modifying `out_descs`.
pub fn schedule_dag_run(
    streams: &[u8],
    max_xdep: &[i32],
    out_descs: &mut [u64],
    base_off: u32,
    dep_join: bool,
) -> Option<DagScheduleStats> {
    let run = streams.len();
    if max_xdep.len() != run || out_descs.len() != run || run > GCL6_DAG_MAX_RUN {
        return None;
    }
    if run < 2 {
        return Some(DagScheduleStats::default());
    }

    let mut smask = 0u32;
    let mut nst = 0u32;
    for &st in streams {
        let s = (st & 31) as u32;
        if (smask & (1u32 << s)) == 0 {
            smask |= 1u32 << s;
            nst += 1;
        }
    }
    if nst < 2 {
        return Some(DagScheduleStats::default());
    }

    let clr_sem = GCL6_DAG_NEXT_MASK
        | GCL6_DAG_FLAG_TAIL_SEM
        | (GCL6_DAG_SEM_MASK << GCL6_DAG_SEM_SHIFT);
    let clr_join = GCL6_DAG_FLAG_WAVE_JOIN
        | GCL6_DAG_BANK_BIT
        | (GCL6_DAG_NBRANCH_MASK << GCL6_DAG_NBRANCH_SHIFT);

    let mut ws = 0usize;
    let mut waves = 0u32;
    let mut emitted_joins = 0u32;
    let mut heads = 0u32;
    let mut joins = 0u32;
    let mut fused_1_to_1 = 0u32;
    let mut fused_n_to_1 = 0u32;
    let mut nb1 = 0u32;
    let mut nb2 = 0u32;
    let mut nb3p = 0u32;
    let mut prev_nb = 0u32;
    let mut prev_tail = 0usize;
    let mut prev_we = 0usize;
    let mut prev_tails = [0usize; GCL6_DAG_MAX_STREAMS];

    let off_i32 = base_off as i32;

    for k in 0..=run {
        let mut split = k == run;
        if !split && k > ws {
            let xd = max_xdep[k];
            let xd_rel = if xd >= off_i32 { xd - off_i32 } else { -1 };
            if xd_rel >= ws as i32 {
                split = true;
            }
            if !split {
                let mut wmask = 0u32;
                let mut wn = 0usize;
                for &st in &streams[ws..=k] {
                    let sj = (st & 31) as u32;
                    if (wmask & (1u32 << sj)) == 0 {
                        wmask |= 1u32 << sj;
                        wn += 1;
                    }
                }
                if wn > GCL6_DAG_MAX_STREAMS_PER_WAVE {
                    split = true;
                }
            }
            if !split && k + 1 == run {
                let s_last = streams[k] & 31;
                for &st in &streams[ws..k] {
                    if (st & 31) != s_last {
                        split = true;
                        break;
                    }
                }
            }
        }

        if split && k > ws {
            let we = k - 1;
            let is_last = k == run;
            let mut prev_on_s = [-1i32; GCL6_DAG_MAX_STREAMS];
            let mut cur_nb = 0u32;
            let mut cur_tail = 0usize;

            for j in ws..=we {
                let sj = (streams[j] & 31) as usize;
                let mut desc = GCL6_DAG_FLAG_VALID | GCL6_DAG_NEXT_NONE;
                if prev_on_s[sj] < 0 {
                    desc |= GCL6_DAG_FLAG_HEAD;
                    heads += 1;
                } else {
                    let p = prev_on_s[sj] as usize;
                    out_descs[p] = (out_descs[p] & !GCL6_DAG_NEXT_MASK) | (j as u64);
                }
                out_descs[j] = desc;
                prev_on_s[sj] = j as i32;
            }

            for &pos in &prev_on_s {
                if pos >= 0 {
                    cur_tail = pos as usize;
                    cur_nb += 1;
                }
            }
            if cur_nb == 1 {
                nb1 += 1;
            } else if cur_nb == 2 {
                nb2 += 1;
            } else if cur_nb >= 3 {
                nb3p += 1;
            }

            if prev_nb == 1 && cur_nb == 1 {
                out_descs[prev_tail] = (out_descs[prev_tail] & !clr_sem) | (ws as u64);
                out_descs[prev_we] &= !clr_join;
                out_descs[ws] &= !GCL6_DAG_FLAG_HEAD;
                heads -= 1;
                joins -= 1;
                emitted_joins -= 1;
                fused_1_to_1 += 1;
            } else if dep_join && (2..=16).contains(&prev_nb) && cur_nb == 1 {
                for &t in &prev_tails[..prev_nb as usize] {
                    out_descs[t] = (out_descs[t] & !clr_sem) | (ws as u64) | GCL6_DAG_FLAG_DEP_DECR;
                }
                out_descs[prev_we] &= !clr_join;
                out_descs[ws] &= !GCL6_DAG_FLAG_HEAD;
                out_descs[ws] |=
                    (prev_nb as u64 & GCL6_DAG_DEP_CNT_MASK) << GCL6_DAG_DEP_CNT_SHIFT;
                heads -= 1;
                joins -= prev_nb;
                emitted_joins -= 1;
                fused_n_to_1 += 1;
            }

            if !is_last {
                let bank_base = if (emitted_joins & 1) != 0 { 8u32 } else { 0u32 };
                let mut nb = 0usize;
                for &pos in &prev_on_s {
                    if pos >= 0 {
                        let t = pos as usize;
                        let slot = (bank_base + nb as u32) as u64;
                        out_descs[t] |= GCL6_DAG_FLAG_TAIL_SEM | (slot << GCL6_DAG_SEM_SHIFT);
                        prev_tails[nb] = t;
                        nb += 1;
                    }
                }
                let bank_bit = if (emitted_joins & 1) != 0 {
                    GCL6_DAG_BANK_BIT
                } else {
                    0
                };
                out_descs[we] |= GCL6_DAG_FLAG_WAVE_JOIN
                    | bank_bit
                    | ((nb as u64 & GCL6_DAG_NBRANCH_MASK) << GCL6_DAG_NBRANCH_SHIFT);
                joins += nb as u32;
                emitted_joins += 1;
                prev_nb = nb as u32;
                prev_tail = cur_tail;
                prev_we = we;
            } else {
                prev_nb = 0;
            }

            waves += 1;
            ws = k;
        }
    }

    Some(DagScheduleStats {
        scheduled: 1,
        streams: nst,
        waves,
        heads,
        joins,
        fused_1_to_1,
        fused_n_to_1,
        nb1,
        nb2,
        nb3p,
    })
}



/// Input descriptor for one coalesced UM-DAG segment in a `k9` event chain.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GclRsK9SegIn {
    pub seg_off: u32,
    pub push_words: u32,
    pub push_va: u64,
    pub k9_idx: u32,
    pub _pad: u32,
}

/// Output summary from emitting a coalesced `k9` UM-DAG chain into the GPFIFO ring.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GclRsK9EmitOut {
    pub new_tag: u32,
    pub new_put: u32,
    pub new_rslot: u32,
    pub emitted: u32,
}

/// Emits a chain of prebuilt UM-DAG segments + per-segment WFI semaphore releases
/// into the userspace GPFIFO ring and 128-byte `gslot` ring.
///
/// Returns `emitted = 0` if `prev_tag` would wrap across 0 (caller falls back to
/// single-segment wrap handling) or if arguments are invalid.
pub fn emit_k9_dag_chain(
    segs: &[GclRsK9SegIn],
    prev_tag: u32,
    mut next_put: u32,
    mut rslot: u32,
    gr_ring_cap: u32,
    va_sem: u64,
    gslot_base_va: u64,
    gslot_base_cpu: *mut u32,
    ring: &mut [u64; 512],
    out_tags: &mut [u32],
    out_rslots: &mut [u32],
) -> GclRsK9EmitOut {
    let n = segs.len();
    if n == 0
        || n > out_tags.len()
        || n > out_rslots.len()
        || gr_ring_cap == 0
        || (gr_ring_cap & (gr_ring_cap - 1)) != 0
        || gslot_base_cpu.is_null()
    {
        return GclRsK9EmitOut::default();
    }
    if prev_tag.checked_add(n as u32).is_none() {
        return GclRsK9EmitOut::default();
    }
    let mut tag = prev_tag;
    let rmask = gr_ring_cap - 1;
    for (i, seg) in segs.iter().enumerate() {
        tag += 1;
        let cur_rslot = rslot & rmask;
        ring[(next_put & 511) as usize] = crate::pushbuf::gpfifo_entry(seg.push_va, seg.push_words);
        next_put = (next_put + 1) & 511;

        let slot_word_off = (cur_rslot as usize) * 32 + 16;
        let slot_slice = unsafe { core::slice::from_raw_parts_mut(gslot_base_cpu.add(slot_word_off), 16) };
        let Some(nw) = crate::pushbuf::emit_sem_execute(slot_slice, va_sem, tag, 0x0010_0001) else { return GclRsK9EmitOut::default(); };
        let va_slot_sem = gslot_base_va + (cur_rslot as u64) * 128 + 64;
        ring[(next_put & 511) as usize] = crate::pushbuf::gpfifo_entry(va_slot_sem, nw as u32);
        next_put = (next_put + 1) & 511;

        out_tags[i] = tag;
        out_rslots[i] = cur_rslot;
        rslot = (cur_rslot + 1) & rmask;
    }
    GclRsK9EmitOut {
        new_tag: tag,
        new_put: next_put,
        new_rslot: rslot,
        emitted: n as u32,
    }
}

// =============================================================================
// Wave 43: Pure DAG Cycle/Topo/Linear-Chain Planner, Dependency Validation &
// Node Parameter Validation (`gcl_cuda_rs_graph_*` FFI exports)
// =============================================================================

pub const GRAPH_CUDA_SUCCESS: i32 = 0;
pub const GRAPH_CUDA_ERROR_INVALID_VALUE: i32 = 1;
pub const GRAPH_CUDA_ERROR_OUT_OF_MEMORY: i32 = 2;
pub const GRAPH_CUDA_ERROR_NOT_SUPPORTED: i32 = 801;

pub const GRAPH_MAX_NODES: usize = 4096;
pub const GRAPH_EDGE_LIMIT: usize = 4 * GRAPH_MAX_NODES;

pub const DAG_ANALYZE_OK: u32 = 0;
pub const DAG_ANALYZE_ERR_CYCLE: u32 = 1;
pub const DAG_ANALYZE_ERR_INVALID_EDGE: u32 = 2;
pub const DAG_ANALYZE_ERR_CAPACITY: u32 = 3;

/// Summary produced by pure Kahn topological sort + cycle & linear-chain analysis.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DagTopologyReport {
    pub status: u32,
    pub is_linear: u32,
    pub root_count: u32,
    pub max_depth: u32,
    pub sorted_count: u32,
    pub edge_count: u32,
}

/// Validated & normalized `gcl_graph_aux` fields for a CUDA Graph memset node.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GclRsGraphMemsetPlan {
    pub dst: u64,
    pub len: usize,
    pub sp: u32,
    pub dp: u32,
    pub w: u32,
    pub h: u32,
    pub val32: u32,
    pub kind: u8,
    pub uc: u8,
    pub _pad: [u8; 2],
}

/// Unpacked `CUDA_MEMSET_NODE_PARAMS` mirror for `cuGraphMemsetNodeGetParams`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GclRsGraphMemsetParamsOut {
    pub dst: u64,
    pub pitch: usize,
    pub value: u32,
    pub element_size: u32,
    pub width: usize,
    pub height: usize,
}

const _: () = {
    assert!(core::mem::size_of::<DagTopologyReport>() == 24);
    assert!(core::mem::size_of::<GclRsGraphMemsetPlan>() == 40);
    assert!(core::mem::size_of::<GclRsGraphMemsetParamsOut>() == 40);
};

/// Pure `#![no_std]` Kahn topological sort, cycle detection, depth computation,
/// and linear-chain detection (`is_linear`).
///
/// Edges are packed as `(dst << 16) | src`. Duplicate edges are ignored for
/// degree/linear-chain accounting only if sorted; invalid edges (`src >= n`,
/// `dst >= n`, or `src == dst`) immediately return `DAG_ANALYZE_ERR_INVALID_EDGE`.
pub fn analyze_dag_topology(
    node_count: u32,
    edges: &[u32],
    mut out_order: Option<&mut [u32]>,
) -> DagTopologyReport {
    let n = node_count as usize;
    if n > GRAPH_MAX_NODES || edges.len() > GRAPH_EDGE_LIMIT {
        return DagTopologyReport {
            status: DAG_ANALYZE_ERR_CAPACITY,
            edge_count: edges.len() as u32,
            ..DagTopologyReport::default()
        };
    }
    if let Some(ref ord) = out_order {
        if ord.len() < n {
            return DagTopologyReport {
                status: DAG_ANALYZE_ERR_CAPACITY,
                edge_count: edges.len() as u32,
                ..DagTopologyReport::default()
            };
        }
    }
    if n == 0 {
        return DagTopologyReport {
            status: if edges.is_empty() {
                DAG_ANALYZE_OK
            } else {
                DAG_ANALYZE_ERR_INVALID_EDGE
            },
            is_linear: 1,
            root_count: 0,
            max_depth: 0,
            sorted_count: 0,
            edge_count: edges.len() as u32,
        };
    }

    let mut in_deg = [0u16; GRAPH_MAX_NODES];
    let mut out_deg = [0u16; GRAPH_MAX_NODES];
    for &e in edges {
        let src = (e & 0xFFFF) as usize;
        let dst = (e >> 16) as usize;
        if src >= n || dst >= n || src == dst {
            return DagTopologyReport {
                status: DAG_ANALYZE_ERR_INVALID_EDGE,
                edge_count: edges.len() as u32,
                ..DagTopologyReport::default()
            };
        }
        in_deg[dst] = in_deg[dst].saturating_add(1);
        out_deg[src] = out_deg[src].saturating_add(1);
    }

    let mut root_count = 0u32;
    let mut all_deg_le_1 = true;
    let mut queue = [0u16; GRAPH_MAX_NODES];
    let mut q_head = 0usize;
    let mut q_tail = 0usize;
    let mut depth = [0u16; GRAPH_MAX_NODES];

    for i in 0..n {
        if in_deg[i] > 1 || out_deg[i] > 1 {
            all_deg_le_1 = false;
        }
        if in_deg[i] == 0 {
            root_count += 1;
            queue[q_tail] = i as u16;
            q_tail += 1;
        }
    }

    let mut sorted = 0usize;
    let mut max_depth = 0u32;
    while q_head < q_tail {
        let u = queue[q_head] as usize;
        q_head += 1;
        if let Some(ref mut ord) = out_order {
            ord[sorted] = u as u32;
        }
        sorted += 1;
        let du = depth[u] as u32;
        if du > max_depth {
            max_depth = du;
        }
        for &e in edges {
            let src = (e & 0xFFFF) as usize;
            if src != u {
                continue;
            }
            let dst = (e >> 16) as usize;
            let cand_depth = depth[u].saturating_add(1);
            if cand_depth > depth[dst] {
                depth[dst] = cand_depth;
            }
            in_deg[dst] = in_deg[dst].saturating_sub(1);
            if in_deg[dst] == 0 {
                queue[q_tail] = dst as u16;
                q_tail += 1;
            }
        }
    }

    if sorted != n {
        return DagTopologyReport {
            status: DAG_ANALYZE_ERR_CYCLE,
            is_linear: 0,
            root_count,
            max_depth,
            sorted_count: sorted as u32,
            edge_count: edges.len() as u32,
        };
    }

    let is_linear = n <= 1 || (root_count == 1 && all_deg_le_1 && edges.len() == n - 1);
    DagTopologyReport {
        status: DAG_ANALYZE_OK,
        is_linear: u32::from(is_linear),
        root_count,
        max_depth,
        sorted_count: sorted as u32,
        edge_count: edges.len() as u32,
    }
}

/// Validates `CUgraphEdgeData` (8 bytes per edge): only all-zero full dependencies are supported.
#[inline]
pub fn validate_edge_data(edge_data: Option<&[u8]>, edge_count: usize) -> i32 {
    if edge_count > GRAPH_EDGE_LIMIT {
        return GRAPH_CUDA_ERROR_INVALID_VALUE;
    }
    if let Some(bytes) = edge_data {
        let Some(need) = edge_count.checked_mul(8) else {
            return GRAPH_CUDA_ERROR_INVALID_VALUE;
        };
        if bytes.len() < need {
            return GRAPH_CUDA_ERROR_INVALID_VALUE;
        }
        for &b in &bytes[..need] {
            if b != 0 {
                return GRAPH_CUDA_ERROR_NOT_SUPPORTED;
            }
        }
    }
    GRAPH_CUDA_SUCCESS
}

/// Validates parent dependency handles for adding a new node to a graph (`gcl_check_parents`).
pub fn check_parent_handles(
    graph: usize,
    refs: &[GclRsGraphNodeRef],
    node_count: u32,
    edge_count: u32,
    deps: &[usize],
) -> i32 {
    let n = deps.len();
    if graph == 0 || n > node_count as usize {
        return GRAPH_CUDA_ERROR_INVALID_VALUE;
    }
    if node_count as usize >= GRAPH_MAX_NODES {
        return GRAPH_CUDA_ERROR_OUT_OF_MEMORY;
    }
    if n == 0 {
        return GRAPH_CUDA_SUCCESS;
    }
    let reserve = 2usize * (GRAPH_MAX_NODES - node_count as usize - 1);
    if (edge_count as usize)
        .checked_add(n)
        .and_then(|v| v.checked_add(reserve))
        .is_none_or(|tot| tot > GRAPH_EDGE_LIMIT)
    {
        return GRAPH_CUDA_ERROR_OUT_OF_MEMORY;
    }
    let mut seen = [0u8; GRAPH_MAX_NODES / 8];
    for &h in deps {
        let Some(src) = validate_node_ref(graph, refs, node_count, h) else {
            return GRAPH_CUDA_ERROR_INVALID_VALUE;
        };
        let s = src as usize;
        let bit = 1u8 << (s & 7);
        if (seen[s >> 3] & bit) != 0 {
            return GRAPH_CUDA_ERROR_INVALID_VALUE;
        }
        seen[s >> 3] |= bit;
    }
    GRAPH_CUDA_SUCCESS
}

/// Atomically validates `(from[i], to[i])` handles, rejects self-loops (`a == b`)
/// and backward edges (`a > b`), checks capacity/edge-data, and applies sorted add/remove.
#[allow(clippy::too_many_arguments)]
pub fn edit_dep_handles(
    graph: usize,
    refs: &[GclRsGraphNodeRef],
    node_count: u32,
    edges: &mut [u32],
    edge_count: &mut u32,
    from: &[usize],
    to: &[usize],
    edge_data: Option<&[u8]>,
    remove_edges: bool,
) -> i32 {
    if graph == 0 || from.len() != to.len() {
        return GRAPH_CUDA_ERROR_INVALID_VALUE;
    }
    let n = from.len();
    if n == 0 {
        return GRAPH_CUDA_SUCCESS;
    }
    let rc = validate_edge_data(edge_data, n);
    if rc != GRAPH_CUDA_SUCCESS {
        return rc;
    }
    if remove_edges {
        if n > *edge_count as usize {
            return GRAPH_CUDA_ERROR_INVALID_VALUE;
        }
    } else {
        let reserve = 2usize * GRAPH_MAX_NODES.saturating_sub(node_count as usize);
        if (*edge_count as usize)
            .checked_add(n)
            .and_then(|v| v.checked_add(reserve))
            .is_none_or(|tot| tot > GRAPH_EDGE_LIMIT)
        {
            return GRAPH_CUDA_ERROR_OUT_OF_MEMORY;
        }
    }
    let mut delta_buf = [0u32; GRAPH_EDGE_LIMIT];
    for i in 0..n {
        let Some(a) = validate_node_ref(graph, refs, node_count, from[i]) else {
            return GRAPH_CUDA_ERROR_INVALID_VALUE;
        };
        let Some(b) = validate_node_ref(graph, refs, node_count, to[i]) else {
            return GRAPH_CUDA_ERROR_INVALID_VALUE;
        };
        if a == b {
            return GRAPH_CUDA_ERROR_INVALID_VALUE;
        }
        if a > b {
            return GRAPH_CUDA_ERROR_NOT_SUPPORTED;
        }
        delta_buf[i] = (b << 16) | a;
    }
    if edit_sorted_edges(edges, edge_count, &mut delta_buf[..n], remove_edges) {
        GRAPH_CUDA_SUCCESS
    } else {
        GRAPH_CUDA_ERROR_INVALID_VALUE
    }
}

/// Collects root node indices (nodes with in-degree 0) from sorted/unsorted packed edges.
/// Returns total number of root nodes; writes up to `out_indices.len()` entries.
pub fn collect_root_nodes(
    node_count: u32,
    edges: &[u32],
    mut out_indices: Option<&mut [u32]>,
) -> usize {
    let n = (node_count as usize).min(GRAPH_MAX_NODES);
    let mut has_parent = [0u8; GRAPH_MAX_NODES / 8];
    for &e in edges {
        let dst = (e >> 16) as usize;
        if dst < n {
            has_parent[dst >> 3] |= 1u8 << (dst & 7);
        }
    }
    let mut count = 0usize;
    for i in 0..n {
        if (has_parent[i >> 3] & (1u8 << (i & 7))) == 0 {
            if let Some(ref mut out) = out_indices {
                if count < out.len() {
                    out[count] = i as u32;
                }
            }
            count += 1;
        }
    }
    count
}

/// Collects incoming (`outgoing == false`) or outgoing (`outgoing == true`) neighbor
/// node indices for `node_idx`. Returns total neighbor count; writes up to `out_indices.len()`.
pub fn collect_node_neighbors(
    node_idx: u32,
    edges: &[u32],
    outgoing: bool,
    mut out_indices: Option<&mut [u32]>,
) -> usize {
    let mut count = 0usize;
    for &e in edges {
        let src = e & 0xFFFF;
        let dst = e >> 16;
        let matches = if outgoing { src == node_idx } else { dst == node_idx };
        if !matches {
            continue;
        }
        if let Some(ref mut out) = out_indices {
            if count < out.len() {
                out[count] = if outgoing { dst } else { src };
            }
        }
        count += 1;
    }
    count
}

/// Maps internal `(kind, orig_kind)` to `CUgraphNodeType` (`cuGraphNodeGetType`).
#[inline]
pub const fn node_type_from_kind(kind: u8, orig_kind: u8) -> i32 {
    let k = if orig_kind != 0 { orig_kind } else { kind };
    match k {
        0 => 0,                         // CU_GRAPH_NODE_TYPE_KERNEL
        1 | 2 | 3 | 14 | 15 | 17 => 1,  // CU_GRAPH_NODE_TYPE_MEMCPY
        4 | 7 | 8 => 2,                 // CU_GRAPH_NODE_TYPE_MEMSET
        5 => 3,                         // CU_GRAPH_NODE_TYPE_HOST
        11 => 4,                        // CU_GRAPH_NODE_TYPE_GRAPH
        6 => 5,                         // CU_GRAPH_NODE_TYPE_EMPTY
        10 => 6,                        // CU_GRAPH_NODE_TYPE_WAIT_EVENT
        9 => 7,                         // CU_GRAPH_NODE_TYPE_EVENT_RECORD
        12 => 10,                       // CU_GRAPH_NODE_TYPE_MEM_ALLOC
        13 => 11,                       // CU_GRAPH_NODE_TYPE_MEM_FREE
        16 => 12,                       // CU_GRAPH_NODE_TYPE_BATCH_MEM_OP
        _ => 0,
    }
}

/// Returns whether a node with `(kind, orig_kind)` supports `cuGraphNodeSetEnabled`.
#[inline]
pub const fn is_switchable_kind(kind: u8, orig_kind: u8) -> bool {
    let k = if orig_kind != 0 { orig_kind } else { kind };
    k <= 4 || k == 7 || k == 8 || k == 14 || k == 15 || k == 17
}

/// Validates and packs `CUDA_MEMSET_NODE_PARAMS` into `GclRsGraphMemsetPlan`.
#[inline]
pub const fn plan_memset_node(
    dst: u64,
    pitch: usize,
    value: u32,
    element_size: u32,
    width: usize,
    height: usize,
) -> Option<GclRsGraphMemsetPlan> {
    let h = if height != 0 { height } else { 1 };
    let Some(len) = width.checked_mul(h) else {
        return None;
    };
    let kind = if element_size == 4 {
        8u8
    } else if element_size == 2 {
        7u8
    } else {
        4u8
    };
    Some(GclRsGraphMemsetPlan {
        dst,
        len,
        sp: pitch as u32,
        dp: pitch as u32,
        w: width as u32,
        h: h as u32,
        val32: value,
        kind,
        uc: value as u8,
        _pad: [0; 2],
    })
}

/// Unpacks internal memset aux fields back to `CUDA_MEMSET_NODE_PARAMS`.
#[inline]
pub const fn unpack_memset_node(
    kind: u8,
    uc: u8,
    val32: u32,
    dst: u64,
    sp: u32,
    w: u32,
    h: u32,
    len: usize,
) -> GclRsGraphMemsetParamsOut {
    GclRsGraphMemsetParamsOut {
        dst,
        pitch: sp as usize,
        value: if kind == 4 { uc as u32 } else { val32 },
        element_size: if kind == 8 {
            4
        } else if kind == 7 {
            2
        } else {
            1
        },
        width: if w != 0 { w as usize } else { len },
        height: if h != 0 { h as usize } else { 1 },
    }
}

// =============================================================================
// C FFI exports (`gcl_cuda_rs_graph_*`)
// =============================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_graph_analyze_dag(
    node_count: u32,
    edges: *const u32,
    edge_count: usize,
    out_order: *mut u32,
    order_cap: usize,
    out_report: *mut DagTopologyReport,
) -> i32 {
    if out_report.is_null() || (edge_count > 0 && edges.is_null()) {
        return 0;
    }
    let eslice = if edge_count == 0 {
        &[][..]
    } else {
        unsafe { core::slice::from_raw_parts(edges, edge_count) }
    };
    let oslice = if out_order.is_null() || order_cap == 0 {
        None
    } else {
        Some(unsafe { core::slice::from_raw_parts_mut(out_order, order_cap) })
    };
    let rep = analyze_dag_topology(node_count, eslice, oslice);
    unsafe { *out_report = rep };
    i32::from(rep.status == DAG_ANALYZE_OK)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_graph_validate_edge_data(
    edge_data: *const u8,
    edge_count: usize,
) -> i32 {
    if edge_data.is_null() {
        return validate_edge_data(None, edge_count);
    }
    if edge_count > GRAPH_EDGE_LIMIT {
        return GRAPH_CUDA_ERROR_INVALID_VALUE;
    }
    let slice = unsafe { core::slice::from_raw_parts(edge_data, edge_count * 8) };
    validate_edge_data(Some(slice), edge_count)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_graph_check_parents(
    graph: *const core::ffi::c_void,
    refs_base: *const GclRsGraphNodeRef,
    node_count: u32,
    edge_count: u32,
    deps: *const *const core::ffi::c_void,
    ndeps: usize,
) -> i32 {
    if graph.is_null() || refs_base.is_null() || (ndeps > 0 && deps.is_null()) {
        return GRAPH_CUDA_ERROR_INVALID_VALUE;
    }
    let refs = unsafe { core::slice::from_raw_parts(refs_base, node_count as usize) };
    let dep_slice = if ndeps == 0 {
        &[][..]
    } else {
        unsafe { core::slice::from_raw_parts(deps as *const usize, ndeps) }
    };
    check_parent_handles(graph as usize, refs, node_count, edge_count, dep_slice)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_graph_edit_dep_handles(
    graph: *const core::ffi::c_void,
    refs_base: *const GclRsGraphNodeRef,
    node_count: u32,
    edges: *mut u32,
    edges_cap: usize,
    io_edge_count: *mut u32,
    from: *const *const core::ffi::c_void,
    to: *const *const core::ffi::c_void,
    edge_data: *const u8,
    count: usize,
    remove_edges: i32,
) -> i32 {
    if graph.is_null()
        || refs_base.is_null()
        || edges.is_null()
        || io_edge_count.is_null()
        || (count > 0 && (from.is_null() || to.is_null()))
    {
        return GRAPH_CUDA_ERROR_INVALID_VALUE;
    }
    if count == 0 {
        return GRAPH_CUDA_SUCCESS;
    }
    if count > GRAPH_EDGE_LIMIT {
        return GRAPH_CUDA_ERROR_INVALID_VALUE;
    }
    let refs = unsafe { core::slice::from_raw_parts(refs_base, node_count as usize) };
    let eslice = unsafe { core::slice::from_raw_parts_mut(edges, edges_cap) };
    let fslice = unsafe { core::slice::from_raw_parts(from as *const usize, count) };
    let tslice = unsafe { core::slice::from_raw_parts(to as *const usize, count) };
    let dslice = if edge_data.is_null() {
        None
    } else {
        Some(unsafe { core::slice::from_raw_parts(edge_data, count * 8) })
    };
    let ecnt = unsafe { &mut *io_edge_count };
    edit_dep_handles(
        graph as usize,
        refs,
        node_count,
        eslice,
        ecnt,
        fslice,
        tslice,
        dslice,
        remove_edges != 0,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_graph_root_nodes(
    node_count: u32,
    edges: *const u32,
    edge_count: usize,
    out_indices: *mut u32,
    cap: usize,
) -> usize {
    let eslice = if edge_count == 0 || edges.is_null() {
        &[][..]
    } else {
        unsafe { core::slice::from_raw_parts(edges, edge_count) }
    };
    let oslice = if out_indices.is_null() || cap == 0 {
        None
    } else {
        Some(unsafe { core::slice::from_raw_parts_mut(out_indices, cap) })
    };
    collect_root_nodes(node_count, eslice, oslice)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_graph_node_neighbors(
    node_idx: u32,
    edges: *const u32,
    edge_count: usize,
    outgoing: i32,
    out_indices: *mut u32,
    cap: usize,
) -> usize {
    let eslice = if edge_count == 0 || edges.is_null() {
        &[][..]
    } else {
        unsafe { core::slice::from_raw_parts(edges, edge_count) }
    };
    let oslice = if out_indices.is_null() || cap == 0 {
        None
    } else {
        Some(unsafe { core::slice::from_raw_parts_mut(out_indices, cap) })
    };
    collect_node_neighbors(node_idx, eslice, outgoing != 0, oslice)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_graph_node_type(kind: u8, orig_kind: u8) -> i32 {
    node_type_from_kind(kind, orig_kind)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_cuda_rs_graph_is_switchable_kind(kind: u8, orig_kind: u8) -> i32 {
    i32::from(is_switchable_kind(kind, orig_kind))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_graph_plan_memset_node(
    dst: u64,
    pitch: usize,
    value: u32,
    element_size: u32,
    width: usize,
    height: usize,
    out_plan: *mut GclRsGraphMemsetPlan,
) -> i32 {
    if out_plan.is_null() {
        return GRAPH_CUDA_ERROR_INVALID_VALUE;
    }
    match plan_memset_node(dst, pitch, value, element_size, width, height) {
        Some(p) => {
            unsafe { *out_plan = p };
            GRAPH_CUDA_SUCCESS
        }
        None => GRAPH_CUDA_ERROR_INVALID_VALUE,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_cuda_rs_graph_unpack_memset_node(
    kind: u8,
    uc: u8,
    val32: u32,
    dst: u64,
    sp: u32,
    w: u32,
    h: u32,
    len: usize,
    out_params: *mut GclRsGraphMemsetParamsOut,
) -> i32 {
    if out_params.is_null() {
        return GRAPH_CUDA_ERROR_INVALID_VALUE;
    }
    unsafe {
        *out_params = unpack_memset_node(kind, uc, val32, dst, sp, w, h, len);
    }
    GRAPH_CUDA_SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_bit_positions_and_roundtrip() {
        assert_eq!(GCL6_DAG_NEXT_NONE, 0xFFFF);
        assert_eq!(GCL6_DAG_SEM_SHIFT, 16);
        assert_eq!(GCL6_DAG_SEM_MASK, 0x1F);
        assert_eq!(GCL6_DAG_BANK_BIT, 1u64 << 21);
        assert_eq!(GCL6_DAG_NBRANCH_SHIFT, 22);
        assert_eq!(GCL6_DAG_NBRANCH_MASK, 0xF);
        assert_eq!(GCL6_DAG_FLAG_VALID, 1u64 << 31);
        assert_eq!(GCL6_DAG_FLAG_HEAD, 1u64 << 32);
        assert_eq!(GCL6_DAG_FLAG_TAIL_SEM, 1u64 << 33);
        assert_eq!(GCL6_DAG_FLAG_WAVE_JOIN, 1u64 << 34);
        assert_eq!(GCL6_DAG_FLAG_DEP_DECR, 1u64 << 35);
        assert_eq!(GCL6_DAG_DEP_CNT_SHIFT, 36);
        assert_eq!(GCL6_DAG_DEP_CNT_MASK, 0xFF);

        let d = DagNodeDesc {
            next: 0x1234,
            sem_slot: 15,
            bank_bit: 1,
            nbranch: 8,
            dep_cnt: 0xAB,
            valid: 1,
            head: 1,
            tail_sem: 1,
            wave_join: 1,
            dep_decr: 0,
            _pad: 0,
        };
        let raw = pack_dag_desc(&d).unwrap();
        assert_eq!(
            raw,
            0x1234u64
                | (15u64 << 16)
                | (1u64 << 21)
                | (8u64 << 22)
                | (1u64 << 31)
                | (1u64 << 32)
                | (1u64 << 33)
                | (1u64 << 34)
                | (0xABu64 << 36)
        );
        assert!(validate_dag_raw(raw));
        let back = unpack_dag_desc(raw).unwrap();
        assert_eq!(back, d);
    }

    #[test]
    fn reject_invalid_and_overflowing_fields() {
        let mut d = DagNodeDesc::new_valid();
        assert!(validate_dag_desc(&d));

        // sem_slot >= 16 rejected in both pack and validate
        d.sem_slot = 16;
        assert_eq!(pack_dag_desc(&d), None);
        assert!(!validate_dag_desc(&d));
        d.sem_slot = 0;

        // nbranch >= 16 rejected
        d.nbranch = 16;
        assert_eq!(pack_dag_desc(&d), None);
        assert!(!validate_dag_desc(&d));
        d.nbranch = 0;

        // bank_bit > 1 rejected
        d.bank_bit = 2;
        assert_eq!(pack_dag_desc(&d), None);
        assert!(!validate_dag_desc(&d));
        d.bank_bit = 0;

        // tail_sem + dep_decr mutually exclusive
        d.tail_sem = 1;
        d.dep_decr = 1;
        d.next = 5;
        assert!(!validate_dag_desc(&d));

        // wave_join with nbranch == 0 rejected
        d = DagNodeDesc::new_valid();
        d.wave_join = 1;
        d.nbranch = 0;
        assert!(!validate_dag_desc(&d));

        // dep_decr with NEXT_NONE rejected
        d = DagNodeDesc::new_valid();
        d.dep_decr = 1;
        d.next = GCL6_DAG_NEXT_NONE as u16;
        assert!(!validate_dag_desc(&d));

        // Reserved bits rejected on unpack/validate_raw
        let raw_bad_low = GCL6_DAG_FLAG_VALID | (1u64 << 26);
        let raw_bad_high = GCL6_DAG_FLAG_VALID | (1u64 << 44);
        assert_eq!(unpack_dag_desc(raw_bad_low), None);
        assert_eq!(unpack_dag_desc(raw_bad_high), None);
        assert!(!validate_dag_raw(raw_bad_low));
        assert!(!validate_dag_raw(raw_bad_high));
        assert!(!validate_dag_raw(
            GCL6_DAG_FLAG_VALID | (20u64 << GCL6_DAG_SEM_SHIFT)
        ));
    }

    #[test]
    fn schedule_two_streams_into_tail_join() {
        // Wave 0: stream 0 (idx 0, 2) and stream 1 (idx 1)
        // Wave 1: tail node on stream 0 (idx 3), isolated because prior wave had 2 streams
        let streams = [0u8, 1u8, 0u8, 0u8];
        let xdep = [-1i32, -1, -1, -1];
        let mut descs = [0u64; 4];

        let st = schedule_dag_run(&streams, &xdep, &mut descs, 0, false).unwrap();
        assert_eq!(st.scheduled, 1);
        assert_eq!(st.streams, 2);
        assert_eq!(st.waves, 2);
        assert_eq!(st.heads, 3);
        assert_eq!(st.joins, 2);

        // Node 0 -> head, next = 2
        let d0 = unpack_dag_desc(descs[0]).unwrap();
        assert!(validate_dag_desc(&d0));
        assert_eq!(d0.head, 1);
        assert_eq!(d0.next, 2);
        assert_eq!(d0.tail_sem, 0);

        // Node 1 -> head, tail_sem slot 1 (stream 1)
        let d1 = unpack_dag_desc(descs[1]).unwrap();
        assert!(validate_dag_desc(&d1));
        assert_eq!(d1.head, 1);
        assert_eq!(d1.tail_sem, 1);
        assert_eq!(d1.sem_slot, 1);

        // Node 2 -> tail_sem slot 0 (stream 0), wave_join nbranch=2
        let d2 = unpack_dag_desc(descs[2]).unwrap();
        assert!(validate_dag_desc(&d2));
        assert_eq!(d2.tail_sem, 1);
        assert_eq!(d2.sem_slot, 0);
        assert_eq!(d2.wave_join, 1);
        assert_eq!(d2.nbranch, 2);

        // Node 3 -> head of wave 1
        let d3 = unpack_dag_desc(descs[3]).unwrap();
        assert!(validate_dag_desc(&d3));
        assert_eq!(d3.head, 1);
        assert_eq!(d3.next, GCL6_DAG_NEXT_NONE as u16);

        // Now test fused N->1 via DEP_DECR / DEP_CNT
        let mut descs_dep = [0u64; 4];
        let st_dep = schedule_dag_run(&streams, &xdep, &mut descs_dep, 0, true).unwrap();
        assert_eq!(st_dep.fused_n_to_1, 1);
        assert_eq!(st_dep.joins, 0);
        assert_eq!(st_dep.heads, 2);
        let d1f = unpack_dag_desc(descs_dep[1]).unwrap();
        let d2f = unpack_dag_desc(descs_dep[2]).unwrap();
        let d3f = unpack_dag_desc(descs_dep[3]).unwrap();
        assert_eq!(d1f.dep_decr, 1);
        assert_eq!(d1f.next, 3);
        assert_eq!(d2f.dep_decr, 1);
        assert_eq!(d2f.next, 3);
        assert_eq!(d2f.wave_join, 0);
        assert_eq!(d3f.head, 0);
        assert_eq!(d3f.dep_cnt, 2);
        assert!(validate_dag_desc(&d1f));
        assert!(validate_dag_desc(&d2f));
        assert!(validate_dag_desc(&d3f));
    }

    #[test]
    fn schedule_wave_1_to_1_fusion_and_bank_flip() {
        // Wave 0: stream 0 (idx 0)
        // Wave 1: stream 1 (idx 1) with xdep pointing at 0 -> fused 1->1
        // Wave 2: stream 0 (idx 2) + stream 1 (idx 3) with xdep pointing at 1 -> bank 0
        // Wave 3: stream 0 (idx 4) -> tail
        let streams = [0u8, 1u8, 0u8, 1u8, 0u8];
        let xdep = [-1i32, 10, 11, -1, -1];
        let mut descs = [0u64; 5];

        let st = schedule_dag_run(&streams, &xdep, &mut descs, 10, false).unwrap();
        assert_eq!(st.scheduled, 1);
        assert_eq!(st.fused_1_to_1, 1);
        let d0 = unpack_dag_desc(descs[0]).unwrap();
        let d1 = unpack_dag_desc(descs[1]).unwrap();
        assert_eq!(d0.next, 1);
        assert_eq!(d0.wave_join, 0);
        assert_eq!(d0.tail_sem, 0);
        assert_eq!(d1.head, 0);
        assert_eq!(d1.wave_join, 1);
        assert_eq!(d1.bank_bit, 0);
        let d3 = unpack_dag_desc(descs[3]).unwrap();
        assert_eq!(d3.wave_join, 1);
        assert_eq!(d3.bank_bit, 1);
        assert_eq!(d3.nbranch, 2);
        assert_eq!(d3.sem_slot, 9);
    }

    #[test]
    fn schedule_single_stream_noop_and_mismatch_rejected() {
        let mut descs = [0u64; 3];
        let st = schedule_dag_run(&[0, 0, 0], &[-1, -1, -1], &mut descs, 0, false).unwrap();
        assert_eq!(st.scheduled, 0);
        assert_eq!(descs, [0, 0, 0]);
        assert!(schedule_dag_run(&[0, 1], &[-1], &mut descs, 0, false).is_none());
    }

    #[test]
    fn edit_sorted_edges_add_remove_and_reject_dups() {
        let mut edges = [0u32; 8];
        let mut cnt = 0u32;
        let mut add1 = [(2u32 << 16) | 0, (1u32 << 16) | 0, (3u32 << 16) | 1];
        assert!(edit_sorted_edges(&mut edges, &mut cnt, &mut add1, false));
        assert_eq!(cnt, 3);
        assert_eq!(&edges[..3], &[(1 << 16) | 0, (2 << 16) | 0, (3 << 16) | 1]);

        // Duplicate add rejected without mutation
        let mut dup = [(2u32 << 16) | 0];
        assert!(!edit_sorted_edges(&mut edges, &mut cnt, &mut dup, false));
        assert_eq!(cnt, 3);

        // Duplicate within delta rejected
        let mut self_dup = [(4u32 << 16) | 2, (4u32 << 16) | 2];
        assert!(!edit_sorted_edges(&mut edges, &mut cnt, &mut self_dup, false));

        // Remove subset
        let mut rem = [(3u32 << 16) | 1, (1u32 << 16) | 0];
        assert!(edit_sorted_edges(&mut edges, &mut cnt, &mut rem, true));
        assert_eq!(cnt, 1);
        assert_eq!(edges[0], (2 << 16) | 0);

        // Removing missing edge rejected
        let mut rem_miss = [(1u32 << 16) | 0];
        assert!(!edit_sorted_edges(&mut edges, &mut cnt, &mut rem_miss, true));
        assert_eq!(cnt, 1);
    }

    #[test]
    fn validate_node_ref_valid_invalid_and_stale() {
        let graph_addr: usize = 0x1000_2000;
        let other_graph: usize = 0x1000_3000;
        let mut refs = [GclRsGraphNodeRef::default(); 4];
        for i in 0..3u32 {
            refs[i as usize] = GclRsGraphNodeRef {
                magic: GCL_GNODE_MAGIC,
                idx: i,
                graph: graph_addr,
            };
        }
        // Valid refs in [0..3)
        for i in 0..3usize {
            let h = (&refs[i] as *const GclRsGraphNodeRef) as usize;
            assert_eq!(validate_node_ref(graph_addr, &refs, 3, h), Some(i as u32));
        }
        // Null graph or null handle
        let h0 = (&refs[0] as *const GclRsGraphNodeRef) as usize;
        assert_eq!(validate_node_ref(0, &refs, 3, h0), None);
        assert_eq!(validate_node_ref(graph_addr, &refs, 3, 0), None);
        // Handle before refs_base or misaligned
        assert_eq!(validate_node_ref(graph_addr, &refs, 3, h0.saturating_sub(16)), None);
        assert_eq!(validate_node_ref(graph_addr, &refs, 3, h0 + 4), None);
        // Out-of-bounds slot (slot 3 >= node_count 3) even if valid magic
        refs[3] = GclRsGraphNodeRef {
            magic: GCL_GNODE_MAGIC,
            idx: 3,
            graph: graph_addr,
        };
        let h3 = (&refs[3] as *const GclRsGraphNodeRef) as usize;
        assert_eq!(validate_node_ref(graph_addr, &refs, 3, h3), None);
        // Stale magic
        let mut bad_magic = refs;
        bad_magic[1].magic = 0xDEAD_BEEF;
        let h1_bm = (&bad_magic[1] as *const GclRsGraphNodeRef) as usize;
        assert_eq!(validate_node_ref(graph_addr, &bad_magic, 3, h1_bm), None);
        // Stale graph pointer (belongs to another graph)
        let mut wrong_graph = refs;
        wrong_graph[1].graph = other_graph;
        let h1_wg = (&wrong_graph[1] as *const GclRsGraphNodeRef) as usize;
        assert_eq!(validate_node_ref(graph_addr, &wrong_graph, 3, h1_wg), None);
        // Mismatched idx field
        let mut wrong_idx = refs;
        wrong_idx[2].idx = 1;
        let h2_wi = (&wrong_idx[2] as *const GclRsGraphNodeRef) as usize;
        assert_eq!(validate_node_ref(graph_addr, &wrong_idx, 3, h2_wi), None);
    }

    #[test]
    fn add_and_remove_sorted_edges_helpers() {
        let mut edges = [0u32; 4];
        let mut cnt = 0u32;
        // Empty delta is a no-op
        let mut empty: [u32; 0] = [];
        assert!(add_sorted_edges(&mut edges, &mut cnt, &mut empty));
        assert!(remove_sorted_edges(&mut edges, &mut cnt, &mut empty));
        assert_eq!(cnt, 0);

        // Insert unsorted batch
        let mut batch = [(3u32 << 16) | 1, (1u32 << 16) | 0, (2u32 << 16) | 0];
        assert!(add_sorted_edges(&mut edges, &mut cnt, &mut batch));
        assert_eq!(cnt, 3);
        assert_eq!(&edges[..3], &[(1 << 16) | 0, (2 << 16) | 0, (3 << 16) | 1]);

        // Capacity overflow rejected without mutation
        let mut overflow = [(4u32 << 16) | 0, (4u32 << 16) | 1];
        assert!(!add_sorted_edges(&mut edges, &mut cnt, &mut overflow));
        assert_eq!(cnt, 3);

        // Duplicate rejected without mutation
        let mut dup = [(2u32 << 16) | 0];
        assert!(!add_sorted_edges(&mut edges, &mut cnt, &mut dup));
        assert_eq!(cnt, 3);

        // Remove middle + tail
        let mut rem = [(3u32 << 16) | 1, (2u32 << 16) | 0];
        assert!(remove_sorted_edges(&mut edges, &mut cnt, &mut rem));
        assert_eq!(cnt, 1);
        assert_eq!(edges[0], (1 << 16) | 0);

        // Removing already-removed edge fails
        let mut rem2 = [(2u32 << 16) | 0];
        assert!(!remove_sorted_edges(&mut edges, &mut cnt, &mut rem2));
        assert_eq!(cnt, 1);
    }

    #[test]
    fn k9_dag_chain_emits_29_segments_and_wraps_ring() {
        let mut segs = [GclRsK9SegIn::default(); 29];
        for i in 0..29 {
            segs[i] = GclRsK9SegIn {
                seg_off: (i * 10) as u32,
                push_words: 120,
                push_va: 0x80_9000_0000 + (i as u64) * 0x1000,
                k9_idx: if i < 28 { (i * 10 + 9) as u32 } else { u32::MAX },
                _pad: 0,
            };
        }
        let mut gslots = [0u32; 256 * 32];
        let mut ring = [0u64; 512];
        let mut out_tags = [0u32; 29];
        let mut out_rslots = [0u32; 29];
        let res = emit_k9_dag_chain(
            &segs,
            100,
            500, // wraps across 512
            250, // wraps across 256
            256,
            0x80_4040_C000,
            0x80_404E_0000,
            gslots.as_mut_ptr(),
            &mut ring,
            &mut out_tags,
            &mut out_rslots,
        );
        assert_eq!(res.emitted, 29);
        assert_eq!(res.new_tag, 129);
        assert_eq!(res.new_put, (500 + 29 * 2) & 511);
        assert_eq!(res.new_rslot, (250 + 29) & 255);
        assert_eq!(out_tags[0], 101);
        assert_eq!(out_tags[28], 129);
        assert_eq!(out_rslots[6], 0); // wrapped from 255 -> 0
        // Verify first and wrapped ring entries are non-zero GPFIFO descriptors
        assert_ne!(ring[500], 0);
        assert_ne!(ring[501], 0);
        assert_ne!(ring[0], 0);
    }

    #[test]
    fn k9_dag_chain_rejects_tag_overflow() {
        let segs = [GclRsK9SegIn { seg_off: 0, push_words: 10, push_va: 0x1000, k9_idx: u32::MAX, _pad: 0 }; 4];
        let mut gslots = [0u32; 32 * 32];
        let mut ring = [0u64; 512];
        let mut out_tags = [0u32; 4];
        let mut out_rslots = [0u32; 4];
        let res = emit_k9_dag_chain(
            &segs,
            u32::MAX - 2,
            0,
            0,
            32,
            0x80_4040_C000,
            0x80_404E_0000,
            gslots.as_mut_ptr(),
            &mut ring,
            &mut out_tags,
            &mut out_rslots,
        );
        assert_eq!(res.emitted, 0);
    }

    #[test]
    fn analyze_dag_linear_chain_diamond_and_cycle() {
        // 1) Empty graph
        let r0 = analyze_dag_topology(0, &[], None);
        assert_eq!(r0.status, DAG_ANALYZE_OK);
        assert_eq!(r0.is_linear, 1);

        // 2) Linear chain: 0 -> 1 -> 2 -> 3
        let lin_edges = [(1u32 << 16) | 0, (2u32 << 16) | 1, (3u32 << 16) | 2];
        let mut ord = [0u32; 4];
        let r_lin = analyze_dag_topology(4, &lin_edges, Some(&mut ord));
        assert_eq!(r_lin.status, DAG_ANALYZE_OK);
        assert_eq!(r_lin.is_linear, 1);
        assert_eq!(r_lin.root_count, 1);
        assert_eq!(r_lin.max_depth, 3);
        assert_eq!(r_lin.sorted_count, 4);
        assert_eq!(ord, [0, 1, 2, 3]);

        // 3) Diamond DAG: 0 -> 1, 0 -> 2, 1 -> 3, 2 -> 3 (acyclic, NOT linear)
        let dia_edges = [
            (1u32 << 16) | 0,
            (2u32 << 16) | 0,
            (3u32 << 16) | 1,
            (3u32 << 16) | 2,
        ];
        let r_dia = analyze_dag_topology(4, &dia_edges, Some(&mut ord));
        assert_eq!(r_dia.status, DAG_ANALYZE_OK);
        assert_eq!(r_dia.is_linear, 0);
        assert_eq!(r_dia.root_count, 1);
        assert_eq!(r_dia.max_depth, 2);
        assert_eq!(ord[0], 0);
        assert_eq!(ord[3], 3);

        // 4) Cycle: 0 -> 1 -> 2 -> 0
        let cyc_edges = [(1u32 << 16) | 0, (2u32 << 16) | 1, (0u32 << 16) | 2];
        let r_cyc = analyze_dag_topology(3, &cyc_edges, None);
        assert_eq!(r_cyc.status, DAG_ANALYZE_ERR_CYCLE);
        assert_eq!(r_cyc.is_linear, 0);
        assert_eq!(r_cyc.sorted_count, 0);

        // 5) Self-loop & out-of-range edge rejected
        let self_loop = [(1u32 << 16) | 1];
        assert_eq!(
            analyze_dag_topology(3, &self_loop, None).status,
            DAG_ANALYZE_ERR_INVALID_EDGE
        );
        let oob = [(5u32 << 16) | 0];
        assert_eq!(
            analyze_dag_topology(3, &oob, None).status,
            DAG_ANALYZE_ERR_INVALID_EDGE
        );
    }

    #[test]
    fn check_parents_and_edit_dep_handles_validation() {
        let graph_addr: usize = 0x2000_0000;
        let mut refs = [GclRsGraphNodeRef::default(); 4];
        for i in 0..4u32 {
            refs[i as usize] = GclRsGraphNodeRef {
                magic: GCL_GNODE_MAGIC,
                idx: i,
                graph: graph_addr,
            };
        }
        let h: [usize; 4] = [
            (&refs[0] as *const GclRsGraphNodeRef) as usize,
            (&refs[1] as *const GclRsGraphNodeRef) as usize,
            (&refs[2] as *const GclRsGraphNodeRef) as usize,
            (&refs[3] as *const GclRsGraphNodeRef) as usize,
        ];

        // Valid distinct parents
        assert_eq!(
            check_parent_handles(graph_addr, &refs, 4, 0, &[h[0], h[2]]),
            GRAPH_CUDA_SUCCESS
        );
        // Duplicate parent rejected
        assert_eq!(
            check_parent_handles(graph_addr, &refs, 4, 0, &[h[1], h[1]]),
            GRAPH_CUDA_ERROR_INVALID_VALUE
        );
        // Invalid handle rejected
        assert_eq!(
            check_parent_handles(graph_addr, &refs, 4, 0, &[0x1234]),
            GRAPH_CUDA_ERROR_INVALID_VALUE
        );

        // Edge data validation
        let zero_ed = [0u8; 16];
        let mut bad_ed = [0u8; 16];
        bad_ed[9] = 1;
        assert_eq!(validate_edge_data(Some(&zero_ed), 2), GRAPH_CUDA_SUCCESS);
        assert_eq!(validate_edge_data(Some(&bad_ed), 2), GRAPH_CUDA_ERROR_NOT_SUPPORTED);

        // Edit dep handles: add (0->1, 0->2, 1->3), reject back-edge (2->1) and self-loop (1->1)
        let mut edges = [0u32; 16];
        let mut ecnt = 0u32;
        assert_eq!(
            edit_dep_handles(
                graph_addr,
                &refs,
                4,
                &mut edges,
                &mut ecnt,
                &[h[0], h[0], h[1]],
                &[h[1], h[2], h[3]],
                Some(&[0u8; 24]),
                false,
            ),
            GRAPH_CUDA_SUCCESS
        );
        assert_eq!(ecnt, 3);
        assert_eq!(
            edit_dep_handles(
                graph_addr,
                &refs,
                4,
                &mut edges,
                &mut ecnt,
                &[h[2]],
                &[h[1]],
                None,
                false,
            ),
            GRAPH_CUDA_ERROR_NOT_SUPPORTED
        );
        assert_eq!(
            edit_dep_handles(
                graph_addr,
                &refs,
                4,
                &mut edges,
                &mut ecnt,
                &[h[1]],
                &[h[1]],
                None,
                false,
            ),
            GRAPH_CUDA_ERROR_INVALID_VALUE
        );
        // Remove (0->2)
        assert_eq!(
            edit_dep_handles(
                graph_addr,
                &refs,
                4,
                &mut edges,
                &mut ecnt,
                &[h[0]],
                &[h[2]],
                None,
                true,
            ),
            GRAPH_CUDA_SUCCESS
        );
        assert_eq!(ecnt, 2);
    }

    #[test]
    fn root_nodes_neighbors_node_types_and_memset_params() {
        // Edges: 0->1, 0->2, 1->3 (node 0 and node 4 are roots)
        let edges = [(1u32 << 16) | 0, (2u32 << 16) | 0, (3u32 << 16) | 1];
        let mut roots = [0u32; 4];
        assert_eq!(collect_root_nodes(5, &edges, Some(&mut roots)), 2);
        assert_eq!(&roots[..2], &[0, 4]);

        let mut nbrs = [0u32; 4];
        assert_eq!(collect_node_neighbors(0, &edges, true, Some(&mut nbrs)), 2);
        assert_eq!(&nbrs[..2], &[1, 2]);
        assert_eq!(collect_node_neighbors(3, &edges, false, Some(&mut nbrs)), 1);
        assert_eq!(nbrs[0], 1);

        // Node types & switchable classification
        assert_eq!(node_type_from_kind(0, 0), 0);
        assert_eq!(node_type_from_kind(0, 14), 1); // orig_kind wins
        assert_eq!(node_type_from_kind(8, 0), 2);
        assert_eq!(node_type_from_kind(9, 0), 7);
        assert_eq!(node_type_from_kind(10, 0), 6);
        assert_eq!(node_type_from_kind(11, 0), 4);
        assert!(is_switchable_kind(0, 0));
        assert!(is_switchable_kind(6, 14));
        assert!(!is_switchable_kind(9, 0));
        assert!(!is_switchable_kind(11, 0));

        // Memset node plan + unpack roundtrip
        let p = plan_memset_node(0x80_0000_1000, 256, 0xAABB_CCDD, 4, 64, 8).unwrap();
        assert_eq!(p.kind, 8);
        assert_eq!(p.len, 512);
        assert_eq!(p.val32, 0xAABB_CCDD);
        let u = unpack_memset_node(p.kind, p.uc, p.val32, p.dst, p.sp, p.w, p.h, p.len);
        assert_eq!(u.dst, 0x80_0000_1000);
        assert_eq!(u.pitch, 256);
        assert_eq!(u.element_size, 4);
        assert_eq!(u.value, 0xAABB_CCDD);
        assert_eq!(u.width, 64);
        assert_eq!(u.height, 8);

        // Overflow rejected
        assert_eq!(plan_memset_node(0x1000, 0, 0, 1, usize::MAX, 2), None);

        // FFI null guards
        unsafe {
            assert_eq!(
                gcl_cuda_rs_graph_analyze_dag(1, core::ptr::null(), 0, core::ptr::null_mut(), 0, core::ptr::null_mut()),
                0
            );
            assert_eq!(
                gcl_cuda_rs_graph_plan_memset_node(0, 0, 0, 1, 1, 1, core::ptr::null_mut()),
                GRAPH_CUDA_ERROR_INVALID_VALUE
            );
            assert_eq!(
                gcl_cuda_rs_graph_unpack_memset_node(4, 0, 0, 0, 0, 0, 0, 0, core::ptr::null_mut()),
                GRAPH_CUDA_ERROR_INVALID_VALUE
            );
        }
    }
}
