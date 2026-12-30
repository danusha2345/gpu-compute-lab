//! `#![no_std]` pure helpers migrated from `win/gcl_kmdf/gcl_nvcuda.c`.
//!
//! Covers:
//! - In-memory mock WDDM buffer/UVA table & IOCTL validation (`MockWddmState`)
//! - Profiler metric descending non-zero sorter (`sort_nonzero_desc`)
//! - Automatic UVA parameter range classification (`uva_param_range_check`)
//! - Stream batch-memory operation validator (`batch_mem_validate_all`)
//! - Graph node routing, equality, D2D/peer-BAR1 fusion predicates (`graph_*`)
//! - Memcpy2D/3D slice/descriptor packing (`memcpy3d_*`, `memcpy2d_*`)
//! - Array/surface/texture & IPC descriptor helpers (`array_*`, `ipc_*`)
//!
//! Zero heap allocations, zero panics.

use crate::spinlock::SpinLock;

pub const CUDA_SUCCESS: i32 = 0;
pub const CUDA_ERROR_INVALID_VALUE: i32 = 1;
pub const CUDA_ERROR_OUT_OF_MEMORY: i32 = 2;
pub const CUDA_ERROR_NOT_SUPPORTED: i32 = 801;

/* ==================== 1. Mock WDDM Table State Machine ==================== */

pub const MOCK_MAX_BUFS: usize = 512;
pub const MOCK_MAX_UVAS: usize = 256;
pub const MOCK_BASE_VA: u64 = 0x80_0000_0000;

pub const GCL6_OP_INIT: u64 = 1;
pub const GCL6_OP_FREE: u64 = 3;
pub const GCL6_OP_ALLOC_VRAM: u64 = 22;
pub const GCL6_OP_BUF_VA: u64 = 23;
pub const GCL6_OP_MEM_INFO: u64 = 26;
pub const GCL6_OP_ALLOC_PINNED: u64 = 27;
pub const GCL6_OP_SYNC: u64 = 28;
pub const GCL6_OP_HW_INFO: u64 = 31;
pub const GCL6_OP_HW_STATUS: u64 = 34;
pub const GCL6_OP_PIN_UVA: u64 = 35;
pub const GCL6_OP_UNPIN_UVA: u64 = 36;
pub const GCL6_OP_TEX_SET: u64 = 56;

pub const MOCK_ACT_FAIL: u32 = 0;
pub const MOCK_ACT_DONE_OK: u32 = 1;
pub const MOCK_ACT_NEED_ALLOC: u32 = 2;
pub const MOCK_ACT_NEED_FREE: u32 = 3;
pub const MOCK_ACT_UNSUPPORTED: u32 = 4;

pub const MOCK_XFER_FAIL: u32 = 0;
pub const MOCK_XFER_H2D_HOST: u32 = 1;
pub const MOCK_XFER_D2H_HOST: u32 = 2;
pub const MOCK_XFER_D2H_VA: u32 = 3;
pub const MOCK_XFER_H2D_VA: u32 = 4;
pub const MOCK_XFER_BATCH_LIST: u32 = 5;
pub const MOCK_XFER_COPY_2D: u32 = 6;

#[derive(Clone, Copy)]
struct MockSlot {
    used: u8,
    va: u64,
    len: usize,
    mem: u64,
}

impl MockSlot {
    const fn empty() -> Self {
        Self { used: 0, va: 0, len: 0, mem: 0 }
    }
}

pub struct MockWddmState {
    bufs: [MockSlot; MOCK_MAX_BUFS],
    uvas: [MockSlot; MOCK_MAX_UVAS],
    next_va: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MockReqResult {
    pub action: u32,
    pub slot_idx: u32,
    pub alloc_size: u64,
    pub va: u64,
    pub mem_ptr: u64,
    pub rep2: u64,
    pub rep3: u64,
    pub rep4: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MockXferResult {
    pub action: u32,
    pub set_offset_one: u32,
    pub dst_ptr: u64,
    pub src_ptr: u64,
    pub bytes: u64,
    pub rep_val: u64,
}

#[inline]
const fn align_up_u64(v: u64, align: u64) -> u64 {
    let mask = align.wrapping_sub(1);
    v.saturating_add(mask) & !mask
}

impl MockWddmState {
    pub const fn new() -> Self {
        Self {
            bufs: [MockSlot::empty(); MOCK_MAX_BUFS],
            uvas: [MockSlot::empty(); MOCK_MAX_UVAS],
            next_va: MOCK_BASE_VA,
        }
    }

    pub fn resolve_va(&self, va: u64, len: usize) -> Option<u64> {
        for s in self.bufs.iter() {
            if s.used != 0 && s.mem != 0 && va >= s.va {
                let off = va.checked_sub(s.va)?;
                if off <= s.len as u64 && (len as u64) <= (s.len as u64).saturating_sub(off) {
                    return s.mem.checked_add(off);
                }
            }
        }
        for s in self.uvas.iter() {
            if s.used != 0 && s.mem != 0 && va >= s.va {
                let off = va.checked_sub(s.va)?;
                if off <= s.len as u64 && (len as u64) <= (s.len as u64).saturating_sub(off) {
                    return s.mem.checked_add(off);
                }
            }
        }
        None
    }

    pub fn plan_req(&mut self, op: u64, hdr2: u64, hdr3: u64) -> MockReqResult {
        let mut r = MockReqResult::default();
        match op {
            GCL6_OP_INIT | GCL6_OP_ALLOC_PINNED => {
                r.action = MOCK_ACT_DONE_OK;
            }
            GCL6_OP_ALLOC_VRAM => {
                let mut sz = align_up_u64(hdr2, 4096);
                if sz == 0 {
                    sz = 4096;
                }
                for (i, s) in self.bufs.iter().enumerate() {
                    if s.used == 0 {
                        r.action = MOCK_ACT_NEED_ALLOC;
                        r.slot_idx = i as u32;
                        r.alloc_size = sz;
                        return r;
                    }
                }
                r.action = MOCK_ACT_FAIL;
            }
            GCL6_OP_FREE => {
                if hdr2 >= 1 && hdr2 <= MOCK_MAX_BUFS as u64 {
                    let idx = (hdr2 - 1) as usize;
                    if let Some(slot) = self.bufs.get_mut(idx) {
                        if slot.used != 0 {
                            r.mem_ptr = slot.mem;
                            *slot = MockSlot::empty();
                            r.action = MOCK_ACT_NEED_FREE;
                            r.rep2 = 1;
                            return r;
                        }
                    }
                }
                r.action = MOCK_ACT_DONE_OK;
                r.rep2 = 1;
            }
            GCL6_OP_BUF_VA => {
                if hdr2 >= 1 && hdr2 <= MOCK_MAX_BUFS as u64 {
                    if let Some(slot) = self.bufs.get((hdr2 - 1) as usize) {
                        if slot.used != 0 {
                            r.action = MOCK_ACT_DONE_OK;
                            r.rep2 = slot.va;
                            return r;
                        }
                    }
                }
                r.action = MOCK_ACT_FAIL;
            }
            GCL6_OP_MEM_INFO => {
                r.action = MOCK_ACT_DONE_OK;
                r.rep2 = 24u64 << 30;
                r.rep3 = 20u64 << 30;
            }
            GCL6_OP_HW_STATUS => {
                r.action = MOCK_ACT_DONE_OK;
                r.rep2 = 1u64 | 4u64;
            }
            GCL6_OP_SYNC | GCL6_OP_HW_INFO | GCL6_OP_TEX_SET => {
                r.action = MOCK_ACT_DONE_OK;
            }
            GCL6_OP_PIN_UVA => {
                let host_ptr = hdr2;
                let len = hdr3 & !(1u64 << 63);
                if host_ptr == 0 || len == 0 {
                    r.action = MOCK_ACT_FAIL;
                    return r;
                }
                for slot in self.uvas.iter_mut() {
                    if slot.used == 0 {
                        let page_off = host_ptr & 4095u64;
                        let va_base = self.next_va;
                        let aligned_len = align_up_u64(page_off.saturating_add(len), 4096);
                        self.next_va = self
                            .next_va
                            .saturating_add(align_up_u64(aligned_len, 65536));
                        slot.used = 1;
                        slot.va = va_base;
                        slot.len = aligned_len as usize;
                        slot.mem = host_ptr.saturating_sub(page_off);
                        r.action = MOCK_ACT_DONE_OK;
                        r.rep2 = va_base.saturating_add(page_off);
                        return r;
                    }
                }
                r.action = MOCK_ACT_FAIL;
            }
            GCL6_OP_UNPIN_UVA => {
                let gpu_va = hdr2;
                for slot in self.uvas.iter_mut() {
                    if slot.used != 0
                        && gpu_va >= slot.va
                        && gpu_va < slot.va.saturating_add(slot.len as u64)
                    {
                        *slot = MockSlot::empty();
                        break;
                    }
                }
                r.action = MOCK_ACT_DONE_OK;
            }
            _ => {
                r.action = MOCK_ACT_UNSUPPORTED;
            }
        }
        r
    }

    pub fn commit_alloc(&mut self, slot_idx: u32, mem_ptr: u64, alloc_size: u64) -> Option<u64> {
        let slot = self.bufs.get_mut(slot_idx as usize)?;
        if slot.used != 0 || mem_ptr == 0 || alloc_size == 0 {
            return None;
        }
        let va = self.next_va;
        self.next_va = self.next_va.saturating_add(align_up_u64(alloc_size, 65536));
        slot.used = 1;
        slot.va = va;
        slot.len = alloc_size as usize;
        slot.mem = mem_ptr;
        Some(va)
    }

    pub fn plan_xfer(
        &self,
        buf_id: u32,
        is_write: u32,
        offset: u64,
        len: u64,
        user_ptr: u64,
    ) -> MockXferResult {
        let mut r = MockXferResult::default();
        if is_write == 9 {
            r.action = MOCK_XFER_BATCH_LIST;
            r.bytes = len;
            r.rep_val = len;
            return r;
        }
        if is_write == 10 {
            if len < 32 {
                return r;
            }
            r.action = MOCK_XFER_COPY_2D;
            r.bytes = 32;
            r.rep_val = 32;
            return r;
        }
        if buf_id < 1 || (buf_id as usize) > MOCK_MAX_BUFS {
            return r;
        }
        let slot = match self.bufs.get((buf_id - 1) as usize) {
            Some(s) if s.used != 0 => s,
            _ => return r,
        };
        if offset > slot.len as u64 || len > (slot.len as u64).saturating_sub(offset) {
            return r;
        }
        let buf_ptr = match slot.mem.checked_add(offset) {
            Some(p) => p,
            None => return r,
        };
        match is_write {
            1 | 3 => {
                r.action = MOCK_XFER_H2D_HOST;
                r.dst_ptr = buf_ptr;
                r.src_ptr = user_ptr;
                r.bytes = len;
                r.rep_val = len;
            }
            0 | 2 => {
                r.action = MOCK_XFER_D2H_HOST;
                r.dst_ptr = user_ptr;
                r.src_ptr = buf_ptr;
                r.bytes = len;
                r.rep_val = len;
            }
            5 | 8 => {
                let dp = match self.resolve_va(user_ptr, len as usize) {
                    Some(p) => p,
                    None => return r,
                };
                r.action = MOCK_XFER_D2H_VA;
                r.dst_ptr = dp;
                r.src_ptr = buf_ptr;
                r.bytes = len;
                r.rep_val = len;
                r.set_offset_one = if is_write == 8 { 1 } else { 0 };
            }
            6 | 7 => {
                let sp = match self.resolve_va(user_ptr, len as usize) {
                    Some(p) => p,
                    None => return r,
                };
                r.action = MOCK_XFER_H2D_VA;
                r.dst_ptr = buf_ptr;
                r.src_ptr = sp;
                r.bytes = len;
                r.rep_val = len;
                r.set_offset_one = if is_write == 7 { 1 } else { 0 };
            }
            _ => {}
        }
        r
    }

    pub fn decode_inline_copy(&self, prog_id: u32, param_bytes: u32, params: &[u8]) -> Option<(u64, u64, usize)> {
        if prog_id != 0xFFFF || param_bytes < 20 || params.len() < 20 {
            return None;
        }
        let s_va = read_u64_le(params, 0)?;
        let d_va = read_u64_le(params, 8)?;
        let n32 = read_u32_le(params, 16)?;
        let nb = (n32 as usize).checked_mul(16)?;
        let sp = self.resolve_va(s_va, nb)?;
        let dp = self.resolve_va(d_va, nb)?;
        Some((dp, sp, nb))
    }
}

pub static MOCK_WDDM: SpinLock<MockWddmState> = SpinLock::new(MockWddmState::new());

/* ==================== 2. Low-level LE readers & Sorter ==================== */

#[inline]
fn read_u32_le(b: &[u8], off: usize) -> Option<u32> {
    let end = off.checked_add(4)?;
    let s = b.get(off..end)?;
    Some(u32::from_le_bytes([
        *s.first()?,
        *s.get(1)?,
        *s.get(2)?,
        *s.get(3)?,
    ]))
}

#[inline]
fn read_u64_le(b: &[u8], off: usize) -> Option<u64> {
    let lo = read_u32_le(b, off)? as u64;
    let hi = read_u32_le(b, off.checked_add(4)?)? as u64;
    Some(lo | (hi << 32))
}

/// Collect indices of non-zero elements in `ops`, sorted descending by count.
pub fn sort_nonzero_desc(ops: &[u64], out_order: &mut [u32]) -> usize {
    let mut nz = 0usize;
    let limit = if ops.len() < out_order.len() { ops.len() } else { out_order.len() };
    let mut i = 0usize;
    while i < ops.len() && nz < limit {
        if ops.get(i).copied().unwrap_or(0) != 0 {
            if let Some(slot) = out_order.get_mut(nz) {
                *slot = i as u32;
                nz += 1;
            }
        }
        i += 1;
    }
    let mut a = 0usize;
    while a < nz {
        let mut best = a;
        let mut b = a + 1;
        while b < nz {
            let ib = out_order.get(b).copied().unwrap_or(0) as usize;
            let ibest = out_order.get(best).copied().unwrap_or(0) as usize;
            if ops.get(ib).copied().unwrap_or(0) > ops.get(ibest).copied().unwrap_or(0) {
                best = b;
            }
            b += 1;
        }
        if best != a {
            let va = out_order.get(a).copied().unwrap_or(0);
            let vb = out_order.get(best).copied().unwrap_or(0);
            if let Some(sa) = out_order.get_mut(a) { *sa = vb; }
            if let Some(sb) = out_order.get_mut(best) { *sb = va; }
        }
        a += 1;
    }
    nz
}

/* ==================== 3. Env Flags & Auto-UVA Classifier ==================== */

/// Return flag bits for `GCL6_PROF` (bit 7 + optional bit 8) and `GCL6_VRAM_CACHE` (`"0"` -> bit 9).
#[inline]
pub fn classify_env_value(flag_kind: u32, first_byte: u8, as_int: i32) -> u32 {
    match flag_kind {
        0 => if first_byte != 0 { 1 } else { 0 }, // presence flag
        1 => {
            if first_byte != 0 && first_byte != b'0' {
                (1u32 << 7) | if as_int >= 2 { 1u32 << 8 } else { 0 }
            } else {
                0
            }
        }
        2 => if first_byte == b'0' { 1u32 << 9 } else { 0 },
        _ => 0,
    }
}

/// Check whether a raw 64-bit kernel param falls in host-UVA or portable-GPU-UVA range.
/// Returns bitmask: bit 0 = in_host, bit 1 = in_port_gpu.
#[inline]
pub fn uva_param_range_check(raw: u64, host_lo: u64, host_hi: u64, port_lo: u64, port_hi: u64) -> u32 {
    let mut mask = 0u32;
    if host_lo < host_hi && raw >= host_lo && raw < host_hi {
        mask |= 1;
    }
    if port_lo < port_hi && raw >= port_lo && raw < port_hi {
        mask |= 2;
    }
    mask
}

/// Compute aligned scan bounds `(start, end)` for a kernel param slot, or `None` if skipped.
#[inline]
pub fn uva_kp_slot_bounds(off: u16, sz: u16, pbytes: usize) -> Option<(usize, usize)> {
    if sz < 8 {
        return None;
    }
    let start = off as usize;
    let end = start.checked_add(sz as usize)?;
    if sz > 8 && (start & 7) != 0 {
        return None;
    }
    let clamped = if end < pbytes { end } else { pbytes };
    if start.checked_add(8)? > clamped {
        return None;
    }
    Some((start, clamped))
}

/* ==================== 4. Stream Batch-Memory Op Validator ==================== */

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BatchMemCheck {
    pub cuda_rc: i32,
    pub needs_lookup: u32,
    pub width_bytes: u32,
    pub _pad: u32,
    pub addr: u64,
}

/// Validate one 48-byte `CUstreamBatchMemOpParams` entry.
pub fn batch_mem_validate_entry(entry: &[u8], v2: bool) -> BatchMemCheck {
    let mut out = BatchMemCheck::default();
    let op = match read_u32_le(entry, 0) {
        Some(v) => v,
        None => {
            out.cuda_rc = CUDA_ERROR_INVALID_VALUE;
            return out;
        }
    };
    if op == 6 || op == 3 {
        let f = read_u32_le(entry, 4).unwrap_or(0);
        if op == 6 && v2 && f <= 1 {
            out.cuda_rc = CUDA_SUCCESS;
            return out;
        }
        out.cuda_rc = if op == 3 && f == 0 {
            CUDA_ERROR_NOT_SUPPORTED
        } else {
            CUDA_ERROR_INVALID_VALUE
        };
        return out;
    }
    if op != 1 && op != 2 && op != 4 && op != 5 {
        out.cuda_rc = CUDA_ERROR_INVALID_VALUE;
        return out;
    }
    let f = read_u32_le(entry, 24).unwrap_or(0);
    if op == 1 || op == 4 {
        if (f & !0x4000_0003u32) != 0 {
            out.cuda_rc = CUDA_ERROR_INVALID_VALUE;
            return out;
        }
        if (f & 0x4000_0000u32) != 0 {
            out.cuda_rc = CUDA_ERROR_NOT_SUPPORTED;
            return out;
        }
    } else if f > 1 {
        out.cuda_rc = CUDA_ERROR_INVALID_VALUE;
        return out;
    }
    out.addr = read_u64_le(entry, 8).unwrap_or(0);
    out.width_bytes = if op <= 2 { 4 } else { 8 };
    out.needs_lookup = 1;
    out.cuda_rc = CUDA_SUCCESS;
    out
}

/* ==================== 5. Graph Node Helpers ==================== */

/// Return whether two packed `gcl_graph_aux` scalar tuples represent the same operation.
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn graph_aux_eq(
    orig_kind: u8,
    new_kind: u8,
    uc_a: u8,
    uc_b: u8,
    val_a: u32,
    val_b: u32,
    dst_a: u64,
    dst_b: u64,
    src_a: u64,
    src_b: u64,
    len_a: u64,
    len_b: u64,
    sp_a: u32,
    sp_b: u32,
    dp_a: u32,
    dp_b: u32,
    w_a: u32,
    w_b: u32,
    h_a: u32,
    h_b: u32,
) -> bool {
    orig_kind == new_kind
        && uc_a == uc_b
        && val_a == val_b
        && dst_a == dst_b
        && src_a == src_b
        && len_a == len_b
        && sp_a == sp_b
        && dp_a == dp_b
        && w_a == w_b
        && h_a == h_b
}

/// Decide peer-BAR1 fusion direction for a kind=15 cross-device D2D graph node.
/// Returns: 0 = cannot fuse, 1 = pull via dst (`ddev == ex_dev`), 2 = push via src (`sdev == ex_dev`).
#[inline]
pub fn graph_peer_bar1_side(
    sdev: i32,
    ddev: i32,
    ex_dev: i32,
    src_va: u64,
    dst_va: u64,
    len: u64,
) -> u32 {
    if sdev == ddev || len < 16 || ((src_va | dst_va | len) & 15) != 0 {
        return 0;
    }
    if sdev == ex_dev {
        2
    } else if ddev == ex_dev {
        1
    } else {
        0
    }
}

/// Map `CUgraphNodeParams.type` to payload offset delta (`16` for memcpy nodes, `0` otherwise)
/// and supported flags (bit 0 = add, bit 1 = node set, bit 2 = exec set).
#[inline]
pub fn graph_node_type_info(node_type: i32, out_payload_off: &mut u32) -> u32 {
    *out_payload_off = if node_type == 1 { 16 } else { 0 };
    match node_type {
        0 => 0b111, // kernel
        1 => 0b111, // memcpy
        2 => 0b111, // memset
        3 => 0b111, // host
        4 => 0b101, // child graph (add + exec set)
        5 => 0b001, // empty (add)
        6 => 0b111, // event wait
        7 => 0b111, // event record
        10 => 0b001, // mem alloc
        11 => 0b001, // mem free
        13 => 0b001, // conditional
        _ => 0,
    }
}

/* ==================== 6. Memcpy 2D / 3D Helpers ==================== */

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Memcpy3dSliceStep {
    pub src_y: u64,
    pub dst_y: u64,
    pub src_pitch: u64,
    pub dst_pitch: u64,
}

/// Compute slice Y offsets and resolved pitches for slice `z` of a `CUDA_MEMCPY3D` copy.
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn memcpy3d_slice_step(
    width_bytes: u64,
    height: u64,
    src_y_base: u64,
    src_z_base: u64,
    src_pitch: u64,
    src_height: u64,
    dst_y_base: u64,
    dst_z_base: u64,
    dst_pitch: u64,
    dst_height: u64,
    z: u64,
    out: &mut Memcpy3dSliceStep,
) -> bool {
    let sp = if src_pitch != 0 { src_pitch } else { width_bytes };
    let dp = if dst_pitch != 0 { dst_pitch } else { width_bytes };
    let sh = if src_height != 0 { src_height } else { height };
    let dh = if dst_height != 0 { dst_height } else { height };
    let sz = match src_z_base.checked_add(z).and_then(|v| v.checked_mul(sh)).and_then(|v| src_y_base.checked_add(v)) {
        Some(v) => v,
        None => return false,
    };
    let dz = match dst_z_base.checked_add(z).and_then(|v| v.checked_mul(dh)).and_then(|v| dst_y_base.checked_add(v)) {
        Some(v) => v,
        None => return false,
    };
    *out = Memcpy3dSliceStep { src_y: sz, dst_y: dz, src_pitch: sp, dst_pitch: dp };
    true
}

/// Compute whether a 2D H2D async graph-capture node should snapshot host memory.
#[inline]
pub fn memcpy2d_needs_h2d_snap(st: i32, dt: i32, src: u64, len: u64) -> bool {
    st == 1 && dt == 2 && src != 0 && len > 0 && len <= (64u64 * 1024 * 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_wddm_alloc_pin_xfer_free_roundtrip() {
        let mut st = MockWddmState::new();
        let req = st.plan_req(GCL6_OP_ALLOC_VRAM, 100, 0);
        assert_eq!(req.action, MOCK_ACT_NEED_ALLOC);
        assert_eq!(req.alloc_size, 4096);
        let va = st.commit_alloc(req.slot_idx, 0x1000_0000, 4096).unwrap();
        assert_eq!(va, MOCK_BASE_VA);

        let bva = st.plan_req(GCL6_OP_BUF_VA, (req.slot_idx + 1) as u64, 0);
        assert_eq!(bva.action, MOCK_ACT_DONE_OK);
        assert_eq!(bva.rep2, va);

        assert_eq!(st.resolve_va(va + 16, 64), Some(0x1000_0010));
        assert_eq!(st.resolve_va(va + 4090, 64), None);

        let pin = st.plan_req(GCL6_OP_PIN_UVA, 0x2000_0100, 256);
        assert_eq!(pin.action, MOCK_ACT_DONE_OK);
        assert_eq!(st.resolve_va(pin.rep2, 128), Some(0x2000_0100));

        let xfer = st.plan_xfer(req.slot_idx + 1, 6, 0, 128, pin.rep2);
        assert_eq!(xfer.action, MOCK_XFER_H2D_VA);
        assert_eq!(xfer.dst_ptr, 0x1000_0000);
        assert_eq!(xfer.src_ptr, 0x2000_0100);

        let mut params = [0u8; 20];
        params[0..8].copy_from_slice(&pin.rep2.to_le_bytes());
        params[8..16].copy_from_slice(&va.to_le_bytes());
        params[16..20].copy_from_slice(&4u32.to_le_bytes());
        assert_eq!(
            st.decode_inline_copy(0xFFFF, 20, &params),
            Some((0x1000_0000, 0x2000_0100, 64))
        );

        let unpin = st.plan_req(GCL6_OP_UNPIN_UVA, pin.rep2, 0);
        assert_eq!(unpin.action, MOCK_ACT_DONE_OK);
        assert_eq!(st.resolve_va(pin.rep2, 16), None);

        let fr = st.plan_req(GCL6_OP_FREE, (req.slot_idx + 1) as u64, 0);
        assert_eq!(fr.action, MOCK_ACT_NEED_FREE);
        assert_eq!(fr.mem_ptr, 0x1000_0000);
    }

    #[test]
    fn sort_nonzero_metrics_descending() {
        let ops = [0u64, 10, 0, 50, 3, 50, 0];
        let mut order = [0u32; 8];
        let nz = sort_nonzero_desc(&ops, &mut order);
        assert_eq!(nz, 4);
        assert_eq!(ops[order[0] as usize], 50);
        assert_eq!(ops[order[1] as usize], 50);
        assert_eq!(order[2], 1);
        assert_eq!(order[3], 4);
    }

    #[test]
    fn env_uva_and_batch_mem_checks() {
        assert_eq!(classify_env_value(1, b'2', 2), (1 << 7) | (1 << 8));
        assert_eq!(classify_env_value(1, b'0', 0), 0);
        assert_eq!(classify_env_value(2, b'0', 0), 1 << 9);
        assert_eq!(uva_param_range_check(0x150, 0x100, 0x200, 0x300, 0x400), 1);
        assert_eq!(uva_param_range_check(0x350, 0x100, 0x200, 0x300, 0x400), 2);
        assert_eq!(uva_kp_slot_bounds(0, 8, 16), Some((0, 8)));
        assert_eq!(uva_kp_slot_bounds(4, 16, 32), None);

        let mut e = [0u8; 48];
        e[0..4].copy_from_slice(&1u32.to_le_bytes()); // WAIT32
        e[8..16].copy_from_slice(&0x1234u64.to_le_bytes());
        let r = batch_mem_validate_entry(&e, false);
        assert_eq!(r.cuda_rc, CUDA_SUCCESS);
        assert_eq!(r.needs_lookup, 1);
        assert_eq!(r.width_bytes, 4);
        assert_eq!(r.addr, 0x1234);

        e[24..28].copy_from_slice(&0x4000_0000u32.to_le_bytes());
        assert_eq!(batch_mem_validate_entry(&e, false).cuda_rc, CUDA_ERROR_NOT_SUPPORTED);

        let mut membar = [0u8; 48];
        membar[0..4].copy_from_slice(&6u32.to_le_bytes());
        assert_eq!(batch_mem_validate_entry(&membar, true).cuda_rc, CUDA_SUCCESS);
        assert_eq!(batch_mem_validate_entry(&membar, false).cuda_rc, CUDA_ERROR_INVALID_VALUE);
    }

    #[test]
    fn graph_and_memcpy3d_helpers() {
        assert_eq!(graph_peer_bar1_side(0, 1, 0, 0x100, 0x200, 64), 2);
        assert_eq!(graph_peer_bar1_side(0, 1, 1, 0x100, 0x200, 64), 1);
        assert_eq!(graph_peer_bar1_side(0, 0, 0, 0x100, 0x200, 64), 0);
        assert_eq!(graph_peer_bar1_side(0, 1, 0, 0x101, 0x200, 64), 0);

        let mut off = 0u32;
        assert_eq!(graph_node_type_info(1, &mut off), 0b111);
        assert_eq!(off, 16);
        assert_eq!(graph_node_type_info(13, &mut off), 0b001);
        assert_eq!(graph_node_type_info(99, &mut off), 0);

        assert!(graph_aux_eq(1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10));
        assert!(!graph_aux_eq(1, 2, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10));

        let mut step = Memcpy3dSliceStep::default();
        assert!(memcpy3d_slice_step(64, 4, 1, 2, 0, 0, 0, 1, 128, 8, 3, &mut step));
        assert_eq!(step.src_pitch, 64);
        assert_eq!(step.dst_pitch, 128);
        assert_eq!(step.src_y, 1 + 5 * 4);
        assert_eq!(step.dst_y, 4 * 8);
        assert!(memcpy2d_needs_h2d_snap(1, 2, 0x1000, 1024));
        assert!(!memcpy2d_needs_h2d_snap(2, 2, 0x1000, 1024));
    }
}

pub const GCL_GNODE_MAGIC: u32 = 0x474E_4F44;

/// Validate a graph node handle tuple via canonical rules.
#[inline]
pub fn graph_validate_node_ref(
    magic: u32,
    has_graph: bool,
    idx: u32,
    count: u32,
    ptr_match: bool,
) -> i32 {
    if magic != GCL_GNODE_MAGIC || !has_graph || idx >= count || !ptr_match {
        CUDA_ERROR_INVALID_VALUE
    } else {
        CUDA_SUCCESS
    }
}

/// Validate graph node slot availability before insertion.
#[inline]
pub fn graph_validate_add_slot(has_graph: bool, has_meta: bool, count: u32, max_nodes: u32) -> i32 {
    if !has_graph || !has_meta {
        return CUDA_ERROR_INVALID_VALUE;
    }
    if count >= max_nodes {
        return CUDA_ERROR_OUT_OF_MEMORY;
    }
    CUDA_SUCCESS
}

/// Return the effective original kind of a graph node (preserving lowered nodes).
#[inline]
pub fn graph_effective_kind(orig_kind: u8, kind: u8) -> u8 {
    if orig_kind != 0 { orig_kind } else { kind }
}

/// Check if a node's effective kind is allowed under bitmask `allowed_mask` (up to kind 31).
#[inline]
pub fn graph_exec_kind_allowed(orig_kind: u8, kind: u8, allowed_mask: u32) -> bool {
    let k = graph_effective_kind(orig_kind, kind);
    if k >= 32 {
        return false;
    }
    (allowed_mask & (1u32 << (k as u32))) != 0
}

/// Return true when a 2D device-to-device copy has non-overflowing, disjoint spans
/// and fits within hardware CE 2D pitch/extent limits.
#[inline]
pub fn memcpy2d_ce_disjoint(sd: u64, dd: u64, sp: u64, dp: u64, w: u64, h: u64) -> bool {
    if h == 0 || sp > 0x7FFF_FFFF || dp > 0x7FFF_FFFF || w > 0xFFFF_FFFF || h > 0xFFFF_FFFF {
        return false;
    }
    let s_span = match h.checked_sub(1).and_then(|v| v.checked_mul(sp)).and_then(|v| v.checked_add(w)) {
        Some(v) => v,
        None => return false,
    };
    let d_span = match h.checked_sub(1).and_then(|v| v.checked_mul(dp)).and_then(|v| v.checked_add(w)) {
        Some(v) => v,
        None => return false,
    };
    let s_end = match sd.checked_add(s_span) { Some(v) => v, None => return false };
    let d_end = match dd.checked_add(d_span) { Some(v) => v, None => return false };
    d_end <= sd || s_end <= dd
}

#[cfg(test)]
mod batch2_tests {
    use super::*;

    #[test]
    fn graph_ref_slot_kind_and_ce_disjoint() {
        assert_eq!(graph_validate_node_ref(GCL_GNODE_MAGIC, true, 0, 4, true), CUDA_SUCCESS);
        assert_eq!(graph_validate_node_ref(0xDEAD, true, 0, 4, true), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(graph_validate_node_ref(GCL_GNODE_MAGIC, true, 4, 4, true), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(graph_validate_node_ref(GCL_GNODE_MAGIC, true, 1, 4, false), CUDA_ERROR_INVALID_VALUE);

        assert_eq!(graph_validate_add_slot(true, true, 10, 64), CUDA_SUCCESS);
        assert_eq!(graph_validate_add_slot(false, true, 0, 64), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(graph_validate_add_slot(true, true, 64, 64), CUDA_ERROR_OUT_OF_MEMORY);

        assert_eq!(graph_effective_kind(15, 0), 15);
        assert_eq!(graph_effective_kind(0, 5), 5);
        assert!(graph_exec_kind_allowed(15, 0, (1 << 1) | (1 << 15)));
        assert!(!graph_exec_kind_allowed(5, 0, (1 << 9) | (1 << 10)));

        assert!(memcpy2d_ce_disjoint(0x1000, 0x2000, 128, 128, 64, 4));
        assert!(!memcpy2d_ce_disjoint(0x1000, 0x1080, 128, 128, 64, 4));
        assert!(!memcpy2d_ce_disjoint(0x1000, 0x2000, 0x8000_0000, 128, 64, 4));
        assert!(!memcpy2d_ce_disjoint(u64::MAX - 8, 0x2000, 128, 128, 64, 4));
    }
}
/// Pack launch geometry and 20-byte params for the inline 0xFFFF D2D copy kernel.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InlineD2dLaunch {
    pub grid_x: u32,
    pub block_x: u32,
    pub prog_id: u32,
    pub param_bytes: u32,
    pub params: [u8; 20],
}

pub fn pack_inline_d2d_launch(src_va: u64, dst_va: u64, byte_count: u64) -> Option<InlineD2dLaunch> {
    if byte_count < 16 || ((byte_count | src_va | dst_va) & 15) != 0 {
        return None;
    }
    let n_vec = byte_count / 16;
    if n_vec > u32::MAX as u64 {
        return None;
    }
    let mut blocks = n_vec.saturating_add(255) / 256;
    if blocks > 4096 {
        blocks = 4096;
    }
    if blocks == 0 {
        blocks = 1;
    }
    let mut params = [0u8; 20];
    let s = src_va.to_le_bytes();
    let d = dst_va.to_le_bytes();
    let n = (n_vec as u32).to_le_bytes();
    if let Some(dst) = params.get_mut(0..8) { dst.copy_from_slice(&s); }
    if let Some(dst) = params.get_mut(8..16) { dst.copy_from_slice(&d); }
    if let Some(dst) = params.get_mut(16..20) { dst.copy_from_slice(&n); }
    Some(InlineD2dLaunch {
        grid_x: blocks as u32,
        block_x: 256,
        prog_id: 0xFFFF,
        param_bytes: 20,
        params,
    })
}

/// Write kernel parameter byte offsets into `out_ptrs[ord] = base_ptr + off`.
pub fn fill_kernel_param_ptrs(
    base_ptr: u64,
    kp_ords: &[u16],
    kp_offs: &[u16],
    out_ptrs: &mut [u64],
) {
    for p in out_ptrs.iter_mut() {
        *p = 0;
    }
    let n = if kp_ords.len() < kp_offs.len() { kp_ords.len() } else { kp_offs.len() };
    let mut i = 0usize;
    while i < n {
        let ord = kp_ords.get(i).copied().unwrap_or(u16::MAX) as usize;
        let off = kp_offs.get(i).copied().unwrap_or(0) as u64;
        if let Some(slot) = out_ptrs.get_mut(ord) {
            *slot = base_ptr.wrapping_add(off);
        }
        i += 1;
    }
}

#[cfg(test)]
mod batch4_tests {
    use super::*;

    #[test]
    fn inline_d2d_and_kparam_ptrs() {
        let p = pack_inline_d2d_launch(0x1000, 0x2000, 4096).unwrap();
        assert_eq!(p.prog_id, 0xFFFF);
        assert_eq!(p.grid_x, 1);
        assert_eq!(p.block_x, 256);
        assert_eq!(p.param_bytes, 20);
        assert_eq!(u32::from_le_bytes([p.params[16], p.params[17], p.params[18], p.params[19]]), 256);
        assert!(pack_inline_d2d_launch(0x1001, 0x2000, 64).is_none());
        assert!(pack_inline_d2d_launch(0x1000, 0x2000, 8).is_none());

        let mut ptrs = [99u64; 4];
        fill_kernel_param_ptrs(0x5000, &[0, 2, 99], &[0, 16, 24], &mut ptrs);
        assert_eq!(ptrs, [0x5000, 0, 0x5010, 0]);
    }
}