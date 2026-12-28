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
}
