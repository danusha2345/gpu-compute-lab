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


/* ==================== 7. Per-Context CU_LIMIT_STACK_SIZE & Unbounded-Stack LMEM ==================== */

pub const CU_LIMIT_STACK_SIZE: i32 = 0;
pub const GCL_STACK_LIMIT_DEFAULT: usize = 1024;
pub const GCL_STACK_LIMIT_MAX: usize = 16 * 1024 * 1024;
pub const GCL_LMEM_CAP_U32: u32 = 0x00FF_FDA0;
const MAX_CTX_STACK_SLOTS: usize = 64;
const MAX_UNBOUNDED_STACK_FUNCS: usize = 2048;

/// Clamp a requested `CU_LIMIT_STACK_SIZE` cleanly to `[0, 16 MiB]`.
#[inline]
pub const fn clamp_stack_limit(val: usize) -> usize {
    if val > GCL_STACK_LIMIT_MAX {
        GCL_STACK_LIMIT_MAX
    } else {
        val
    }
}

/// Compute effective per-thread local memory bytes at launch time.
/// When `is_unbounded_stack` is true (`EIATTR_MAX_STACK_SIZE == 0xFFFFFFFF`, e.g. recursive
/// device calls in `gpucc`), uses `max(fn_lmem, ctx_stack_limit)`, capped to `GCL_LMEM_CAP_U32`
/// and aligned up to 32 bytes.
#[inline]
pub const fn compute_effective_lmem(
    fn_lmem: u32,
    is_unbounded: bool,
    ctx_stack_limit: usize,
) -> u32 {
    if !is_unbounded {
        return fn_lmem;
    }
    let clamped = clamp_stack_limit(ctx_stack_limit) as u64;
    // Dynamic CUDA call stack (CU_LIMIT_STACK_SIZE) sits ON TOP OF static local frame.
    let mut eff = (fn_lmem as u64).saturating_add(clamped);
    if eff > GCL_LMEM_CAP_U32 as u64 {
        eff = GCL_LMEM_CAP_U32 as u64;
    }
    if eff != 0 {
        ((eff as u32).saturating_add(31)) & !31u32
    } else {
        0
    }
}

#[derive(Clone, Copy)]
struct CtxStackSlot {
    used: bool,
    ctx_key: u64,
    limit: usize,
}

impl CtxStackSlot {
    const fn empty() -> Self {
        Self { used: false, ctx_key: 0, limit: GCL_STACK_LIMIT_DEFAULT }
    }
}

pub struct CtxStackLimitTable {
    slots: [CtxStackSlot; MAX_CTX_STACK_SLOTS],
}

impl CtxStackLimitTable {
    pub const fn new() -> Self {
        Self { slots: [CtxStackSlot::empty(); MAX_CTX_STACK_SLOTS] }
    }

    pub fn set(&mut self, ctx_key: u64, raw_val: usize) -> usize {
        let clamped = clamp_stack_limit(raw_val);
        let mut free_idx: Option<usize> = None;
        for (i, s) in self.slots.iter_mut().enumerate() {
            if s.used && s.ctx_key == ctx_key {
                s.limit = clamped;
                return clamped;
            }
            if !s.used && free_idx.is_none() {
                free_idx = Some(i);
            }
        }
        if let Some(i) = free_idx {
            self.slots[i] = CtxStackSlot { used: true, ctx_key, limit: clamped };
        }
        clamped
    }

    pub fn get(&self, ctx_key: u64) -> usize {
        for s in self.slots.iter() {
            if s.used && s.ctx_key == ctx_key {
                return s.limit;
            }
        }
        GCL_STACK_LIMIT_DEFAULT
    }

    pub fn clear(&mut self, ctx_key: u64) {
        for s in self.slots.iter_mut() {
            if s.used && s.ctx_key == ctx_key {
                *s = CtxStackSlot::empty();
                break;
            }
        }
    }
}

#[derive(Clone, Copy)]
struct UnboundedFuncSlot {
    used: bool,
    func_handle: u64,
    mod_handle: u64,
}

impl UnboundedFuncSlot {
    const fn empty() -> Self {
        Self { used: false, func_handle: 0, mod_handle: 0 }
    }
}

pub struct UnboundedStackTable {
    slots: [UnboundedFuncSlot; MAX_UNBOUNDED_STACK_FUNCS],
}

impl UnboundedStackTable {
    pub const fn new() -> Self {
        Self { slots: [UnboundedFuncSlot::empty(); MAX_UNBOUNDED_STACK_FUNCS] }
    }

    pub fn set(&mut self, func_handle: u64, mod_handle: u64, is_unbounded: bool) {
        if func_handle == 0 {
            return;
        }
        let mut free_idx: Option<usize> = None;
        for (i, s) in self.slots.iter_mut().enumerate() {
            if s.used && s.func_handle == func_handle {
                if is_unbounded {
                    s.mod_handle = mod_handle;
                } else {
                    *s = UnboundedFuncSlot::empty();
                }
                return;
            }
            if !s.used && free_idx.is_none() {
                free_idx = Some(i);
            }
        }
        if is_unbounded {
            if let Some(i) = free_idx {
                self.slots[i] = UnboundedFuncSlot { used: true, func_handle, mod_handle };
            }
        }
    }

    pub fn is_unbounded(&self, func_handle: u64) -> bool {
        if func_handle == 0 {
            return false;
        }
        for s in self.slots.iter() {
            if s.used && s.func_handle == func_handle {
                return true;
            }
        }
        false
    }

    pub fn clear_module(&mut self, mod_handle: u64) {
        if mod_handle == 0 {
            return;
        }
        for s in self.slots.iter_mut() {
            if s.used && s.mod_handle == mod_handle {
                *s = UnboundedFuncSlot::empty();
            }
        }
    }
}

pub static CTX_STACK_LIMITS: SpinLock<CtxStackLimitTable> = SpinLock::new(CtxStackLimitTable::new());
pub static UNBOUNDED_STACK_FUNCS: SpinLock<UnboundedStackTable> = SpinLock::new(UnboundedStackTable::new());

pub fn effective_func_lmem(fn_lmem: u32, func_handle: u64, ctx_key: u64) -> u32 {
    let is_unb = UNBOUNDED_STACK_FUNCS.lock().is_unbounded(func_handle);
    if !is_unb {
        return fn_lmem;
    }
    let lim = CTX_STACK_LIMITS.lock().get(ctx_key);
    compute_effective_lmem(fn_lmem, true, lim)
}

/* ==================== 8. Fixed-Buffer Formatter & QPC Microsecond Profiler ==================== */

struct BufWriter<'a> {
    buf: &'a mut [u8],
    pos: usize,
}

impl<'a> BufWriter<'a> {
    fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn finish(self) -> usize {
        if !self.buf.is_empty() {
            let term = if self.pos < self.buf.len() { self.pos } else { self.buf.len() - 1 };
            self.buf[term] = 0;
        }
        self.pos
    }
}

impl<'a> core::fmt::Write for BufWriter<'a> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let cap = self.buf.len().saturating_sub(1);
        let avail = cap.saturating_sub(self.pos);
        let bytes = s.as_bytes();
        let n = if bytes.len() < avail { bytes.len() } else { avail };
        if n > 0 {
            if let Some(dst) = self.buf.get_mut(self.pos..self.pos + n) {
                dst.copy_from_slice(&bytes[..n]);
                self.pos += n;
            }
        }
        Ok(())
    }
}

pub const QP_SYNC_BUCKETS: usize = 8;
pub const QP_INC_GL_UM_LIN: u32 = 0;
pub const QP_INC_GL_UM_DAG: u32 = 1;
pub const QP_INC_GL_IOCTL: u32 = 2;
pub const QP_INC_H2D_W32: u32 = 3;
pub const QP_INC_H2D_CE2RING: u32 = 4;
pub const QP_INC_H2D_CE2UVA: u32 = 5;
pub const QP_INC_H2D_STAGE: u32 = 6;
pub const QP_INC_H2D_MDL: u32 = 7;
pub const QP_INC_H2D_BATCH: u32 = 8;
pub const QP_INC_CARVE: u32 = 9;
pub const QP_INC_CCFG: u32 = 10;

pub const QP_TIMED_GL: u32 = 0;
pub const QP_TIMED_GL_UPD: u32 = 1;
pub const QP_TIMED_GL_AUX: u32 = 2;
pub const QP_TIMED_GL_TAIL: u32 = 3;
pub const QP_TIMED_H2D: u32 = 4;
pub const QP_TIMED_H2DA: u32 = 5;
pub const QP_TIMED_D2H: u32 = 6;
pub const QP_TIMED_D2HA: u32 = 7;
pub const QP_TIMED_LK: u32 = 8;
pub const QP_TIMED_FB: u32 = 9;

#[derive(Clone, Copy)]
pub struct QpcProfState {
    pub gl_cnt: i64,
    pub gl_ticks: i64,
    pub gl_um_lin: i64,
    pub gl_um_dag: i64,
    pub gl_ioctl: i64,
    pub gl_upd_cnt: i64,
    pub gl_upd_ticks: i64,
    pub gl_aux_cnt: i64,
    pub gl_aux_ticks: i64,
    pub gl_aux_kind: [i64; 20],
    pub gl_tail_cnt: i64,
    pub gl_tail_ticks: i64,
    pub gl_nodes: i64,
    pub sync_cnt: i64,
    pub sync_ticks: i64,
    pub sync_um: i64,
    pub sync_ioctl: i64,
    pub sync_bcnt: [i64; QP_SYNC_BUCKETS],
    pub sync_bticks: [i64; QP_SYNC_BUCKETS],
    pub h2d_cnt: i64,
    pub h2d_bytes: i64,
    pub h2d_ticks: i64,
    pub h2da_cnt: i64,
    pub h2da_bytes: i64,
    pub h2da_ticks: i64,
    pub h2d_p_w32: i64,
    pub h2d_p_ce2ring: i64,
    pub h2d_p_ce2uva: i64,
    pub h2d_p_stage: i64,
    pub h2d_p_mdl: i64,
    pub h2d_p_batch: i64,
    pub d2h_cnt: i64,
    pub d2h_bytes: i64,
    pub d2h_ticks: i64,
    pub d2ha_cnt: i64,
    pub d2ha_bytes: i64,
    pub d2ha_ticks: i64,
    pub lk_cnt: i64,
    pub lk_ticks: i64,
    pub fb_cnt: i64,
    pub fb_ticks: i64,
    pub apw_cnt: i64,
    pub apw_max: i64,
    pub apw_hr_milli: i64,
    pub l2p_cnt: i64,
    pub l2p_max: i64,
    pub carve_cnt: i64,
    pub ccfg_cnt: i64,
}

impl QpcProfState {
    pub const fn new() -> Self {
        Self {
            gl_cnt: 0, gl_ticks: 0, gl_um_lin: 0, gl_um_dag: 0, gl_ioctl: 0,
            gl_upd_cnt: 0, gl_upd_ticks: 0, gl_aux_cnt: 0, gl_aux_ticks: 0,
            gl_aux_kind: [0; 20], gl_tail_cnt: 0, gl_tail_ticks: 0, gl_nodes: 0,
            sync_cnt: 0, sync_ticks: 0, sync_um: 0, sync_ioctl: 0,
            sync_bcnt: [0; QP_SYNC_BUCKETS], sync_bticks: [0; QP_SYNC_BUCKETS],
            h2d_cnt: 0, h2d_bytes: 0, h2d_ticks: 0, h2da_cnt: 0, h2da_bytes: 0, h2da_ticks: 0,
            h2d_p_w32: 0, h2d_p_ce2ring: 0, h2d_p_ce2uva: 0, h2d_p_stage: 0, h2d_p_mdl: 0, h2d_p_batch: 0,
            d2h_cnt: 0, d2h_bytes: 0, d2h_ticks: 0, d2ha_cnt: 0, d2ha_bytes: 0, d2ha_ticks: 0,
            lk_cnt: 0, lk_ticks: 0, fb_cnt: 0, fb_ticks: 0,
            apw_cnt: 0, apw_max: 0, apw_hr_milli: 0,
            l2p_cnt: 0, l2p_max: 0, carve_cnt: 0, ccfg_cnt: 0,
        }
    }

    pub fn inc(&mut self, id: u32, delta: i64) {
        match id {
            QP_INC_GL_UM_LIN => self.gl_um_lin += delta,
            QP_INC_GL_UM_DAG => self.gl_um_dag += delta,
            QP_INC_GL_IOCTL => self.gl_ioctl += delta,
            QP_INC_H2D_W32 => self.h2d_p_w32 += delta,
            QP_INC_H2D_CE2RING => self.h2d_p_ce2ring += delta,
            QP_INC_H2D_CE2UVA => self.h2d_p_ce2uva += delta,
            QP_INC_H2D_STAGE => self.h2d_p_stage += delta,
            QP_INC_H2D_MDL => self.h2d_p_mdl += delta,
            QP_INC_H2D_BATCH => self.h2d_p_batch += delta,
            QP_INC_CARVE => self.carve_cnt += delta,
            QP_INC_CCFG => self.ccfg_cnt += delta,
            _ => {}
        }
    }

    pub fn add_timed(&mut self, kind: u32, extra: i64, ticks: i64) -> i64 {
        match kind {
            QP_TIMED_GL => {
                self.gl_cnt += 1;
                self.gl_ticks += ticks;
                self.gl_nodes += extra;
                self.gl_cnt
            }
            QP_TIMED_GL_UPD => {
                self.gl_upd_cnt += 1;
                self.gl_upd_ticks += ticks;
                self.gl_upd_cnt
            }
            QP_TIMED_GL_AUX => {
                self.gl_aux_ticks += ticks;
                self.gl_aux_cnt
            }
            QP_TIMED_GL_TAIL => {
                self.gl_tail_cnt += 1;
                self.gl_tail_ticks += ticks;
                self.gl_tail_cnt
            }
            QP_TIMED_H2D => {
                self.h2d_cnt += 1;
                self.h2d_bytes += extra;
                self.h2d_ticks += ticks;
                self.h2d_cnt
            }
            QP_TIMED_H2DA => {
                self.h2da_cnt += 1;
                self.h2da_bytes += extra;
                self.h2da_ticks += ticks;
                self.h2da_cnt
            }
            QP_TIMED_D2H => {
                self.d2h_cnt += 1;
                self.d2h_bytes += extra;
                self.d2h_ticks += ticks;
                self.d2h_cnt
            }
            QP_TIMED_D2HA => {
                self.d2ha_cnt += 1;
                self.d2ha_bytes += extra;
                self.d2ha_ticks += ticks;
                self.d2ha_cnt
            }
            QP_TIMED_LK => {
                self.lk_cnt += 1;
                self.lk_ticks += ticks;
                self.lk_cnt
            }
            QP_TIMED_FB => {
                self.fb_cnt += 1;
                self.fb_ticks += ticks;
                self.fb_cnt
            }
            _ => 0,
        }
    }

    pub fn inc_aux_kind(&mut self, aux_kind: u32) {
        self.gl_aux_cnt += 1;
        if (aux_kind as usize) < self.gl_aux_kind.len() {
            self.gl_aux_kind[aux_kind as usize] += 1;
        }
    }

    pub fn record_sync(&mut self, mut bkt: i32, why: &[u8], via_um: i32, dt: i64) -> i64 {
        if bkt < 0 || (bkt as usize) >= QP_SYNC_BUCKETS {
            bkt = 0;
        }
        if bkt == 0 {
            if why == b"stream_sync" {
                bkt = 1;
            } else if why == b"ctx_sync" {
                bkt = 2;
            } else if why == b"graph_h2d" {
                bkt = 7;
            } else if why == b"h2d_uva_async" {
                bkt = 4;
            }
        }
        self.sync_cnt += 1;
        self.sync_ticks += dt;
        if via_um == 1 {
            self.sync_um += 1;
        } else if via_um == 2 {
            self.sync_ioctl += 1;
        }
        self.sync_bcnt[bkt as usize] += 1;
        self.sync_bticks[bkt as usize] += dt;
        self.sync_cnt
    }

    pub fn record_apw(&mut self, nb: i64, hr_milli: i64) {
        self.apw_cnt += 1;
        if nb > self.apw_max {
            self.apw_max = nb;
        }
        self.apw_hr_milli = hr_milli;
    }

    pub fn record_l2p(&mut self, val: i64) {
        self.l2p_cnt += 1;
        if val > self.l2p_max {
            self.l2p_max = val;
        }
    }

    pub fn format_report(&self, pid: u32, w32_on: i32, freq: i64, out: &mut [u8]) -> usize {
        use core::fmt::Write;
        let f = if freq > 0 { freq as f64 } else { 10_000_000.0 };
        let to_ms = 1000.0 / f;
        let to_us = 1_000_000.0 / f;
        const BNAMES: [&str; QP_SYNC_BUCKETS] = [
            "other", "stream", "ctx", "dtoh", "htod", "event", "gr_tail", "gr_h2d",
        ];
        let avg_us = |ticks: i64, cnt: i64| -> f64 {
            if cnt != 0 { (ticks as f64) * to_us / (cnt as f64) } else { 0.0 }
        };
        let mut w = BufWriter::new(out);
        let _ = writeln!(w, "\n[QPC-PROF pid={}] w32={} freq={:.0} Hz", pid, w32_on, f);
        let _ = writeln!(
            w,
            "  cuGraphLaunch: cnt={} nodes={} cpu={:.3}ms ({:.1}us/call) um_lin={} um_dag={} ioctl={}",
            self.gl_cnt, self.gl_nodes, (self.gl_ticks as f64) * to_ms,
            avg_us(self.gl_ticks, self.gl_cnt), self.gl_um_lin, self.gl_um_dag, self.gl_ioctl
        );
        let _ = writeln!(
            w,
            "    upd: cnt={} {:.3}ms | aux: cnt={} {:.3}ms | tail: cnt={} {:.3}ms",
            self.gl_upd_cnt, (self.gl_upd_ticks as f64) * to_ms,
            self.gl_aux_cnt, (self.gl_aux_ticks as f64) * to_ms,
            self.gl_tail_cnt, (self.gl_tail_ticks as f64) * to_ms
        );
        if self.gl_aux_cnt != 0 {
            let _ = write!(w, "    aux_kinds:");
            for (k, &v) in self.gl_aux_kind.iter().enumerate() {
                if v != 0 {
                    let _ = write!(w, " k{}={}", k, v);
                }
            }
            let _ = writeln!(w);
        }
        let _ = writeln!(
            w,
            "  sync_dev_hw: cnt={} total={:.3}ms ({:.1}us/call) um_spin={} ioctl={}",
            self.sync_cnt, (self.sync_ticks as f64) * to_ms,
            avg_us(self.sync_ticks, self.sync_cnt), self.sync_um, self.sync_ioctl
        );
        let _ = write!(w, "    sync_buckets:");
        for i in 0..QP_SYNC_BUCKETS {
            if self.sync_bcnt[i] != 0 {
                let _ = write!(w, " {}={}({:.2}ms)", BNAMES[i], self.sync_bcnt[i], (self.sync_bticks[i] as f64) * to_ms);
            }
        }
        let _ = writeln!(w);
        let _ = writeln!(
            w,
            "  HtoD:  cnt={} bytes={} total={:.3}ms ({:.1}us/call) | HtoDA: cnt={} bytes={} total={:.3}ms ({:.1}us/call)",
            self.h2d_cnt, self.h2d_bytes, (self.h2d_ticks as f64) * to_ms, avg_us(self.h2d_ticks, self.h2d_cnt),
            self.h2da_cnt, self.h2da_bytes, (self.h2da_ticks as f64) * to_ms, avg_us(self.h2da_ticks, self.h2da_cnt)
        );
        let _ = writeln!(
            w,
            "    h2d_paths: w32={} ce2_ring={} ce2_uva={} stage={} mdl={} batch={}",
            self.h2d_p_w32, self.h2d_p_ce2ring, self.h2d_p_ce2uva,
            self.h2d_p_stage, self.h2d_p_mdl, self.h2d_p_batch
        );
        let _ = writeln!(
            w,
            "  DtoH:  cnt={} bytes={} total={:.3}ms ({:.1}us/call) | DtoHA: cnt={} bytes={} total={:.3}ms ({:.1}us/call)",
            self.d2h_cnt, self.d2h_bytes, (self.d2h_ticks as f64) * to_ms, avg_us(self.d2h_ticks, self.d2h_cnt),
            self.d2ha_cnt, self.d2ha_bytes, (self.d2ha_ticks as f64) * to_ms, avg_us(self.d2ha_ticks, self.d2ha_cnt)
        );
        let _ = writeln!(
            w,
            "  LaunchKernel: cnt={} total={:.3}ms ({:.1}us/call) | flush_batch: cnt={} total={:.3}ms ({:.1}us/call)",
            self.lk_cnt, (self.lk_ticks as f64) * to_ms, avg_us(self.lk_ticks, self.lk_cnt),
            self.fb_cnt, (self.fb_ticks as f64) * to_ms, avg_us(self.fb_ticks, self.fb_cnt)
        );
        let _ = writeln!(
            w,
            "  features: apw_cnt={}(max={},hr={:.3}) l2persist_cnt={}(max={}) carveout_cnt={} cachecfg_cnt={}",
            self.apw_cnt, self.apw_max, (self.apw_hr_milli as f64) / 1000.0,
            self.l2p_cnt, self.l2p_max, self.carve_cnt, self.ccfg_cnt
        );
        w.finish()
    }
}

pub static QPC_PROF: SpinLock<QpcProfState> = SpinLock::new(QpcProfState::new());

/* ==================== 9. Host-Pinned & Lazy VRAM Shadow Table ==================== */

pub const HOST_PIN_MAX: usize = 1024;
pub const HOST_PIN_DEVS: usize = 64;

#[derive(Clone, Copy)]
struct HostPinEntry {
    host: u64,
    req_len: usize,
    alloc_len: usize,
    shadow_dptr: [u64; HOST_PIN_DEVS],
    owner_dev: i32,
    flags: u32,
    is_valloc: u8,
    used: u8,
}

impl HostPinEntry {
    const fn empty() -> Self {
        Self {
            host: 0,
            req_len: 0,
            alloc_len: 0,
            shadow_dptr: [0; HOST_PIN_DEVS],
            owner_dev: 0,
            flags: 0,
            is_valloc: 0,
            used: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostPinLookup {
    pub slot: i32,
    pub _pad: i32,
    pub off: usize,
    pub req_len: usize,
    pub alloc_len: usize,
    pub base_host: u64,
    pub existing_shadow: u64,
}

pub struct HostPinTable {
    entries: [HostPinEntry; HOST_PIN_MAX],
}

impl HostPinTable {
    pub const fn new() -> Self {
        Self { entries: [HostPinEntry::empty(); HOST_PIN_MAX] }
    }

    pub fn record(
        &mut self,
        host: u64,
        req_len: usize,
        alloc_len: usize,
        owner_dev: i32,
        flags: u32,
        is_valloc: bool,
    ) -> i32 {
        let mut free_idx: Option<usize> = None;
        for (i, e) in self.entries.iter_mut().enumerate() {
            if e.used != 0 && e.host == host {
                if req_len > e.req_len { e.req_len = req_len; }
                if alloc_len > e.alloc_len { e.alloc_len = alloc_len; }
                e.flags |= flags;
                if is_valloc { e.is_valloc = 1; }
                return i as i32;
            }
            if e.used == 0 && free_idx.is_none() {
                free_idx = Some(i);
            }
        }
        if let Some(i) = free_idx {
            let e = &mut self.entries[i];
            *e = HostPinEntry::empty();
            e.host = host;
            e.req_len = req_len;
            e.alloc_len = alloc_len;
            e.owner_dev = owner_dev;
            e.flags = flags;
            e.is_valloc = if is_valloc { 1 } else { 0 };
            e.used = 1;
            return i as i32;
        }
        -1
    }

    /// Remove host pin entry. Returns `-1` if not found, `0` if found and `!is_valloc`, `1` if found and `is_valloc`.
    pub fn remove(&mut self, host: u64, caller_only: bool, out_shadows: &mut [u64; HOST_PIN_DEVS]) -> i32 {
        for s in out_shadows.iter_mut() {
            *s = 0;
        }
        for e in self.entries.iter_mut() {
            if e.used != 0 && e.host == host && (!caller_only || e.is_valloc == 0) {
                out_shadows.copy_from_slice(&e.shadow_dptr);
                let was_v = e.is_valloc as i32;
                e.used = 0;
                return was_v;
            }
        }
        -1
    }

    pub fn lookup_for_dev(&self, ptr: u64, cur_dev: i32) -> Option<HostPinLookup> {
        if cur_dev < 0 || (cur_dev as usize) >= HOST_PIN_DEVS {
            return None;
        }
        for (i, e) in self.entries.iter().enumerate() {
            if e.used == 0 || e.host == 0 || ptr < e.host {
                continue;
            }
            let delta = (ptr - e.host) as usize;
            if delta >= e.req_len {
                continue;
            }
            if e.owner_dev != cur_dev && (e.flags & 1) == 0 {
                return None;
            }
            let alen = if e.alloc_len != 0 {
                e.alloc_len
            } else {
                e.req_len.saturating_add(4095) & !4095usize
            };
            return Some(HostPinLookup {
                slot: i as i32,
                _pad: 0,
                off: delta,
                req_len: e.req_len,
                alloc_len: alen,
                base_host: e.host,
                existing_shadow: e.shadow_dptr[cur_dev as usize],
            });
        }
        None
    }

    pub fn commit_shadow(&mut self, slot: i32, base_host: u64, dev: i32, new_shadow: u64) -> u64 {
        if slot < 0 || (slot as usize) >= HOST_PIN_MAX || dev < 0 || (dev as usize) >= HOST_PIN_DEVS {
            return 0;
        }
        let e = &mut self.entries[slot as usize];
        if e.used != 0 && e.host == base_host {
            if e.shadow_dptr[dev as usize] == 0 {
                e.shadow_dptr[dev as usize] = new_shadow;
                new_shadow
            } else {
                e.shadow_dptr[dev as usize]
            }
        } else {
            0
        }
    }

    pub fn get_flags(&self, ptr: u64) -> Option<u32> {
        for e in self.entries.iter() {
            if e.used != 0 && e.host != 0 && ptr >= e.host && ((ptr - e.host) as usize) < e.req_len {
                return Some(e.flags);
            }
        }
        None
    }
}

pub static HOST_PINS: SpinLock<HostPinTable> = SpinLock::new(HostPinTable::new());

/* ==================== 10. UVA Pin Metadata Table ==================== */

pub const UVA_PIN_MAX: usize = 1024;

#[derive(Clone, Copy)]
struct UvaPinSlot {
    host: u64,
    len: usize,
    gpu_va: u64,
    dev: i32,
    flags: u32,
    used: u8,
}

impl UvaPinSlot {
    const fn empty() -> Self {
        Self { host: 0, len: 0, gpu_va: 0, dev: 0, flags: 0, used: 0 }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UvaPinInfo {
    pub host: u64,
    pub len: usize,
    pub gpu_va: u64,
    pub dev: i32,
    pub flags: u32,
    pub slot: u32,
    pub _pad: u32,
}

pub struct UvaPinTable {
    slots: [UvaPinSlot; UVA_PIN_MAX],
    hi_idx: i32,
}

impl UvaPinTable {
    pub const fn new() -> Self {
        Self { slots: [UvaPinSlot::empty(); UVA_PIN_MAX], hi_idx: 0 }
    }

    fn recompute_hi(&mut self) {
        let mut hi = 0i32;
        for (i, s) in self.slots.iter().enumerate() {
            if s.used != 0 && s.host != 0 && s.len != 0 {
                hi = (i + 1) as i32;
            }
        }
        self.hi_idx = hi;
    }

    pub fn clear(&mut self) {
        for s in self.slots.iter_mut() {
            *s = UvaPinSlot::empty();
        }
        self.hi_idx = 0;
    }

    pub fn hi_idx(&self) -> i32 {
        self.hi_idx
    }

    pub fn find_free_slot(&self) -> i32 {
        for (i, s) in self.slots.iter().enumerate() {
            if s.used == 0 {
                return i as i32;
            }
        }
        -1
    }

    pub fn insert(&mut self, slot: u32, dev: i32, host: u64, len: usize, gpu_va: u64, flags: u32) -> bool {
        let Some(s) = self.slots.get_mut(slot as usize) else { return false; };
        *s = UvaPinSlot { host, len, gpu_va, dev, flags, used: 1 };
        self.recompute_hi();
        true
    }

    pub fn remove_slot(&mut self, slot: u32) {
        if let Some(s) = self.slots.get_mut(slot as usize) {
            *s = UvaPinSlot::empty();
            self.recompute_hi();
        }
    }

    pub fn update_existing_flags(&mut self, dev: i32, host: u64, len: usize, add_flags: u32) -> Option<UvaPinInfo> {
        for (i, s) in self.slots.iter_mut().enumerate() {
            if s.used != 0 && s.dev == dev && s.host == host && len <= s.len {
                s.flags |= add_flags & 3;
                return Some(UvaPinInfo {
                    host: s.host, len: s.len, gpu_va: s.gpu_va, dev: s.dev, flags: s.flags, slot: i as u32, _pad: 0,
                });
            }
        }
        None
    }

    pub fn find_next_for_host(&self, host: u64, start_slot: u32) -> Option<UvaPinInfo> {
        let start = start_slot as usize;
        if start >= UVA_PIN_MAX {
            return None;
        }
        for i in start..UVA_PIN_MAX {
            let s = &self.slots[i];
            if s.used != 0 && s.host == host {
                return Some(UvaPinInfo {
                    host: s.host, len: s.len, gpu_va: s.gpu_va, dev: s.dev, flags: s.flags, slot: i as u32, _pad: 0,
                });
            }
        }
        None
    }

    pub fn find_portable_by_base(&self, base_host: u64, flags_mask: u32) -> Option<UvaPinInfo> {
        let lim = (self.hi_idx as usize).min(UVA_PIN_MAX);
        for i in 0..lim {
            let s = &self.slots[i];
            if s.used != 0 && (s.flags & flags_mask) == flags_mask && s.host == base_host {
                return Some(UvaPinInfo {
                    host: s.host, len: s.len, gpu_va: s.gpu_va, dev: s.dev, flags: s.flags, slot: i as u32, _pad: 0,
                });
            }
        }
        None
    }

    /// Find entry containing `ptr` (for `cuMemHostGetDevicePointer_v2` / `gcl_auto_translate_uva_buf_kp`).
    /// Returns `(in_any, optional_portable_info)`.
    pub fn find_containing(&self, ptr: u64, exclude_dev: i32, require_portable: bool) -> (bool, Option<UvaPinInfo>) {
        let lim = (self.hi_idx as usize).min(UVA_PIN_MAX);
        let mut in_any = false;
        for i in 0..lim {
            let s = &self.slots[i];
            if s.used == 0 || s.host == 0 || ptr < s.host || ((ptr - s.host) as usize) >= s.len {
                continue;
            }
            in_any = true;
            if require_portable && (s.flags & 1) == 0 {
                continue;
            }
            if exclude_dev >= 0 && s.dev == exclude_dev {
                continue;
            }
            return (
                true,
                Some(UvaPinInfo {
                    host: s.host, len: s.len, gpu_va: s.gpu_va, dev: s.dev, flags: s.flags, slot: i as u32, _pad: 0,
                }),
            );
        }
        (in_any, None)
    }

    pub fn get_flags(&self, ptr: u64) -> Option<u32> {
        let lim = (self.hi_idx as usize).min(UVA_PIN_MAX);
        for i in 0..lim {
            let s = &self.slots[i];
            if s.used != 0 && s.host != 0 && ptr >= s.host && ((ptr - s.host) as usize) < s.len {
                return Some(s.flags);
            }
        }
        None
    }

    /// Resolve a stream flag address against `dev`'s UVA mappings (GPU VA pass first, then host VA).
    /// Returns `1` + host ptr if found & in bounds, `-1` if out of bounds, `0` if not in UVA.
    pub fn stream_flag_lookup(&self, dev: i32, addr: u64, width: usize) -> (i32, u64) {
        let lim = (self.hi_idx as usize).min(UVA_PIN_MAX);
        for pass in 0..2 {
            for i in 0..lim {
                let s = &self.slots[i];
                if s.used == 0 || s.dev != dev {
                    continue;
                }
                let base = if pass != 0 { s.host } else { s.gpu_va };
                if addr < base {
                    continue;
                }
                let off = (addr - base) as usize;
                if off >= s.len {
                    continue;
                }
                if width > s.len - off {
                    return (-1, 0);
                }
                return (1, s.host.wrapping_add(off as u64));
            }
        }
        (0, 0)
    }
}

pub static UVA_PINS: SpinLock<UvaPinTable> = SpinLock::new(UvaPinTable::new());

/* ==================== 11. Hang-Diag Formatter, Host-Arg, KMDF & Error Helpers ==================== */

#[inline]
pub fn parse_kmdf_index(val: Option<&[u8]>) -> i32 {
    let Some(b) = val else { return -1; };
    if b.len() != 1 || b[0] < b'0' || b[0] > b'9' {
        return -2;
    }
    (b[0] - b'0') as i32
}

/// Match `symbol@ordinal` inside semicolon-separated `GCL6_HOST_POINTER_ARGS`.
pub fn host_arg_selected(table: &[u8], name: &[u8], ordinal: u32) -> bool {
    if table.is_empty() || name.is_empty() || ordinal >= 256 {
        return false;
    }
    let mut start = 0usize;
    while start < table.len() {
        let mut end = start;
        while end < table.len() && table[end] != b';' {
            end += 1;
        }
        let seg = &table[start..end];
        if seg.len() >= name.len() + 2 && &seg[..name.len()] == name && seg[name.len()] == b'@' {
            let digits = &seg[name.len() + 1..];
            let mut v = 0u32;
            let mut ok = !digits.is_empty();
            for &ch in digits {
                if ch < b'0' || ch > b'9' {
                    ok = false;
                    break;
                }
                v = v.saturating_mul(10).saturating_add((ch - b'0') as u32);
                if v >= 256 {
                    ok = false;
                    break;
                }
            }
            if ok && v == ordinal {
                return true;
            }
        }
        start = end.saturating_add(1);
    }
    false
}

/// Format all 7 hardware register banks of `dump_hang_diag` into `out` (NUL-terminated).
pub fn format_hang_diag(tag: &str, regs: &[[u64; 8]; 7], out: &mut [u8]) -> usize {
    use core::fmt::Write;
    let r2 = &regs[0];
    let r3 = &regs[1];
    let r4 = &regs[2];
    let r5 = &regs[3];
    let r6 = &regs[4];
    let r7 = &regs[5];
    let r8 = &regs[6];
    let mut w = BufWriter::new(out);
    let _ = writeln!(
        w,
        "[HANG {tag}] mmu_cf8={:08x} nr_put={:08x} nr_get={:08x} nr_lo={:08x} nr_hi={:08x} nr_sz={:08x} gr_intr={:08x} gr_st={:08x}",
        r2[2] as u32, (r2[2] >> 32) as u32, r2[3] as u32, (r2[3] >> 32) as u32,
        r2[4] as u32, (r2[4] >> 32) as u32, r2[5] as u32, (r2[5] >> 32) as u32
    );
    let _ = writeln!(
        w,
        "[HANG {tag}] wtag={} sem={} gpGet={} gpPut={} hwPut={} gh={} bk=({},{}) ce2p={} ce2s={} ce2n={} ce2gr={} nxt={} lmem={:x}/{}",
        r2[6] as u32, (r2[6] >> 32) as u32,
        (r2[7] & 0xFFFF) as u32, ((r2[7] >> 16) & 0xFFFF) as u32,
        ((r2[7] >> 32) & 0xFFFF) as u32, ((r2[7] >> 48) & 0xFFFF) as u32,
        r3[5] as u32, (r3[5] >> 32) as u32,
        r3[6] as u32, (r3[6] >> 32) as u32,
        (r4[6] >> 32) as u32, r4[7] as u32, (r4[7] >> 32) as u32,
        r3[7], r4[6] as u32
    );
    let _ = writeln!(
        w,
        "[HANG {tag}] ev_cnt={} last_fn=0x{:x} rc_cnt={} xid={} ch={} other_fn=0x{:x} nb={} tlbd={}",
        r5[2] as u32, (r5[2] >> 32) as u32, r5[3] as u32, (r5[3] >> 32) as u32,
        r5[4] as u32, r5[7] as u32, r5[5] as u32, (r5[5] >> 32) as u32
    );
    let _ = writeln!(
        w,
        "[HANG {tag}] rc_pay=[{:08x} {:08x} {:08x} {:08x}] ev_pay=[{:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x}]",
        r6[2] as u32, (r6[2] >> 32) as u32, r6[3] as u32, (r6[3] >> 32) as u32,
        r6[4] as u32, (r6[4] >> 32) as u32, r6[5] as u32, (r6[5] >> 32) as u32,
        r6[6] as u32, (r6[6] >> 32) as u32, r6[7] as u32, (r6[7] >> 32) as u32
    );
    let _ = writeln!(
        w,
        "[HANG {tag}] ring=[{:016x}, {:016x}, {:016x}] push={:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x}",
        r3[2], r3[3], r3[4],
        r4[2] as u32, (r4[2] >> 32) as u32, r4[3] as u32, (r4[3] >> 32) as u32,
        r4[4] as u32, (r4[4] >> 32) as u32, r4[5] as u32, (r4[5] >> 32) as u32
    );
    let _ = writeln!(
        w,
        "[HANG {tag}] 100e20: {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} | {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x}",
        r7[2] as u32, (r7[2] >> 32) as u32, r7[3] as u32, (r7[3] >> 32) as u32,
        r7[4] as u32, (r7[4] >> 32) as u32, r7[5] as u32, (r7[5] >> 32) as u32,
        r7[6] as u32, (r7[6] >> 32) as u32, r7[7] as u32, (r7[7] >> 32) as u32,
        r8[2] as u32, (r8[2] >> 32) as u32, r8[3] as u32, (r8[3] >> 32) as u32
    );
    let _ = writeln!(
        w,
        "[HANG {tag}] 100cf0: {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x} {:08x}",
        r8[4] as u32, (r8[4] >> 32) as u32, r8[5] as u32, (r8[5] >> 32) as u32,
        r8[6] as u32, (r8[6] >> 32) as u32, r8[7] as u32, (r8[7] >> 32) as u32
    );
    w.finish()
}

pub const fn cuda_error_name_cstr(err: i32) -> &'static [u8] {
    match err {
        0 => b"CUDA_SUCCESS\0",
        1 => b"CUDA_ERROR_INVALID_VALUE\0",
        2 => b"CUDA_ERROR_OUT_OF_MEMORY\0",
        3 => b"CUDA_ERROR_NOT_INITIALIZED\0",
        100 => b"CUDA_ERROR_NO_DEVICE\0",
        101 => b"CUDA_ERROR_INVALID_DEVICE\0",
        200 => b"CUDA_ERROR_INVALID_IMAGE\0",
        201 => b"CUDA_ERROR_INVALID_CONTEXT\0",
        217 => b"CUDA_ERROR_PEER_ACCESS_UNSUPPORTED\0",
        301 => b"CUDA_ERROR_FILE_NOT_FOUND\0",
        400 => b"CUDA_ERROR_INVALID_HANDLE\0",
        500 => b"CUDA_ERROR_NOT_FOUND\0",
        600 => b"CUDA_ERROR_NOT_READY\0",
        704 => b"CUDA_ERROR_PEER_ACCESS_ALREADY_ENABLED\0",
        705 => b"CUDA_ERROR_PEER_ACCESS_NOT_ENABLED\0",
        719 => b"CUDA_ERROR_LAUNCH_FAILED\0",
        801 => b"CUDA_ERROR_NOT_SUPPORTED\0",
        _ => b"CUDA_ERROR_UNKNOWN\0",
    }
}

pub const fn cuda_error_string_cstr(err: i32) -> &'static [u8] {
    match err {
        0 => b"no error\0",
        1 => b"invalid argument\0",
        2 => b"out of memory\0",
        3 => b"initialization error\0",
        100 => b"no CUDA-capable device is detected\0",
        101 => b"invalid device ordinal\0",
        200 => b"device kernel image is invalid\0",
        201 => b"invalid device context\0",
        217 => b"peer access is not supported between these two devices\0",
        301 => b"file not found\0",
        400 => b"invalid resource handle\0",
        500 => b"named symbol not found\0",
        600 => b"device not ready\0",
        704 => b"peer access is already enabled\0",
        705 => b"peer access has not been enabled\0",
        719 => b"unspecified launch failure\0",
        801 => b"operation not supported\0",
        _ => b"GCL6-nvcuda error\0",
    }
}

/* ==================== 12. Graph Fuse / Memcpy2D Staging / MemAdvise / Occupancy Helpers ==================== */

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FuseReadLaunch {
    pub grid_x: u32,
    pub block_x: u32,
    pub prog_id: u32,
    pub param_bytes: u32,
    pub params: [u8; 32],
}

/// Pack either a vec4 (`0xFFFF`) or byte-exact 1-row 2D (`0xFFFE`) graph tail-readback launch.
pub fn pack_fuse_read_launch(src_va: u64, dst_va: u64, len: u64) -> Option<FuseReadLaunch> {
    if len == 0 || len > 65536 || src_va == 0 || dst_va == 0 {
        return None;
    }
    let width = len as u32;
    let bits = src_va | dst_va | (width as u64);
    let mut params = [0u8; 32];
    params[0..8].copy_from_slice(&src_va.to_le_bytes());
    params[8..16].copy_from_slice(&dst_va.to_le_bytes());
    if (bits & 15) == 0 {
        let vec = width / 16;
        params[16..20].copy_from_slice(&vec.to_le_bytes());
        Some(FuseReadLaunch {
            grid_x: vec.saturating_add(255) / 256,
            block_x: 256,
            prog_id: 0xFFFF,
            param_bytes: 20,
            params,
        })
    } else {
        let vec = if (bits & 3) == 0 { width / 4 } else { width };
        let rows = 1u32;
        params[16..20].copy_from_slice(&width.to_le_bytes());
        params[20..24].copy_from_slice(&width.to_le_bytes());
        params[24..28].copy_from_slice(&width.to_le_bytes());
        params[28..32].copy_from_slice(&rows.to_le_bytes());
        Some(FuseReadLaunch {
            grid_x: vec.saturating_add(255) / 256,
            block_x: 256,
            prog_id: 0xFFFE,
            param_bytes: 32,
            params,
        })
    }
}

/// Check if a memset graph aux node (`kind == 4|7|8`) is eligible for zero-buffer fusion.
/// Returns byte count `n` when eligible, `0` otherwise.
#[inline]
pub const fn validate_zero_memset_fuse(
    kind: u8,
    uc: u8,
    val32: u32,
    len: u64,
    h: u32,
    dst_va: u64,
    max_zero_bytes: u64,
) -> u64 {
    if h > 1 {
        return 0;
    }
    let (zval, width): (u32, u64) = match kind {
        4 => (uc as u32, 1),
        7 => (val32 & 0xFFFF, 2),
        8 => (val32, 4),
        _ => return 0,
    };
    if zval != 0 {
        return 0;
    }
    let Some(n) = len.checked_mul(width) else { return 0; };
    if n < 16 || n > max_zero_bytes || ((dst_va | n) & 15) != 0 {
        return 0;
    }
    n
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Memcpy2dHostCePlan {
    pub eligible: u32,
    pub host_pitch_ok: u32,
    pub host_span: usize,
    pub dev_span: usize,
    pub stg_need: usize,
}

/// Validate host<->device 2D CE DMA transfer bounds and compute spans & staging requirement.
pub fn plan_memcpy2d_host_ce(
    width: usize,
    height: usize,
    sp: usize,
    dp: usize,
    is_h2d: bool,
    max_stg_bytes: usize,
) -> Memcpy2dHostCePlan {
    let mut out = Memcpy2dHostCePlan::default();
    let dev_pitch = if is_h2d { dp } else { sp };
    let host_pitch = if is_h2d { sp } else { dp };
    if height <= 1 || dev_pitch > 0x7FFF_FFFF || width > 0x7FFF_FFFF || (height as u64) > 0xFFFF_FFFF {
        return out;
    }
    let Some(s_span) = height.checked_sub(1).and_then(|v| v.checked_mul(sp)).and_then(|v| v.checked_add(width)) else {
        return out;
    };
    let Some(d_span) = height.checked_sub(1).and_then(|v| v.checked_mul(dp)).and_then(|v| v.checked_add(width)) else {
        return out;
    };
    out.eligible = 1;
    out.host_pitch_ok = if host_pitch <= 0x7FFF_FFFF { 1 } else { 0 };
    out.host_span = if is_h2d { s_span } else { d_span };
    out.dev_span = if is_h2d { d_span } else { s_span };
    out.stg_need = if width > 0 && height <= max_stg_bytes / width {
        height * width
    } else {
        max_stg_bytes
    };
    out
}

/// Apply `cuMemAdvise` flags to `(read_mostly, pref_loc)`.
#[inline]
pub fn mem_advise_apply(advice: i32, device: i32, read_mostly: &mut i32, pref_loc: &mut i32) {
    match advice {
        1 => *read_mostly = 1,
        2 => *read_mostly = 0,
        3 => *pref_loc = device,
        4 => *pref_loc = -1,
        _ => {}
    }
}

/// Resolve `cuMemRangeGetAttribute` scalar value.
#[inline]
pub const fn mem_range_get_attr(
    attribute: i32,
    has_buf: bool,
    read_mostly: i32,
    pref_loc: i32,
    buf_dev: i32,
    cur_dev: i32,
) -> i32 {
    match attribute {
        1 => if has_buf { read_mostly } else { 0 },
        2 => if has_buf { pref_loc } else { -1 },
        4 => if has_buf { buf_dev } else { cur_dev },
        _ => 0,
    }
}

/// Compute `(min_grid_size, best_block_size)` for `cuOccupancyMaxPotentialBlockSize` when
/// dynamic shared memory is constant across block sizes.
pub fn occ_best_block_size_const(
    max_thr: i32,
    max_blk: i32,
    max_smem: i32,
    regs: u32,
    static_smem: u32,
    dyn_smem: u64,
    block_limit: i32,
    sm_count: i32,
) -> (i32, i32) {
    let lim = if block_limit > 0 && block_limit <= 1024 { block_limit } else { 1024 };
    let mut best_bs = 256i32;
    let mut best_warps = 0i32;
    let mut best_blks = 1i32;
    let mut bs = 32i32;
    while bs <= lim {
        let blks = crate::dev_arch::calc_max_active_blocks_per_sm(
            max_thr, max_blk, max_smem, regs, static_smem, bs, dyn_smem,
        );
        if blks > 0 {
            let warps = blks * (bs / 32);
            if warps > best_warps || (warps == best_warps && bs > best_bs) {
                best_warps = warps;
                best_bs = bs;
                best_blks = blks;
            }
        }
        bs += 32;
    }
    let sms = if sm_count > 0 { sm_count } else { 1 };
    (best_blks * sms, best_bs)
}

#[cfg(test)]
mod track3_tests {
    use super::*;

    #[test]
    fn stack_limit_clamping_and_unbounded_lmem() {
        assert_eq!(clamp_stack_limit(1024), 1024);
        assert_eq!(clamp_stack_limit(64 * 1024 * 1024), GCL_STACK_LIMIT_MAX);
        assert_eq!(compute_effective_lmem(256, false, 8192), 256);
        assert_eq!(compute_effective_lmem(256, true, 1024), 1280);
        assert_eq!(compute_effective_lmem(4096, true, 1024), 5120);
        assert_eq!(compute_effective_lmem(128, true, 1000), 1152); // 128 + 1000 = 1128 -> 32B aligned 1152
        assert_eq!(compute_effective_lmem(128, true, 32 * 1024 * 1024), GCL_LMEM_CAP_U32);

        let mut ct = CtxStackLimitTable::new();
        assert_eq!(ct.get(1), GCL_STACK_LIMIT_DEFAULT);
        assert_eq!(ct.set(1, 32 * 1024 * 1024), GCL_STACK_LIMIT_MAX);
        assert_eq!(ct.get(1), GCL_STACK_LIMIT_MAX);
        assert_eq!(ct.get(2), GCL_STACK_LIMIT_DEFAULT);
        ct.clear(1);
        assert_eq!(ct.get(1), GCL_STACK_LIMIT_DEFAULT);

        let mut ut = UnboundedStackTable::new();
        ut.set(0x1111, 0xAAAA, true);
        assert!(ut.is_unbounded(0x1111));
        assert!(!ut.is_unbounded(0x2222));
        ut.clear_module(0xAAAA);
        assert!(!ut.is_unbounded(0x1111));
    }

    #[test]
    fn qpc_prof_and_hang_diag_formatting() {
        let mut qp = QpcProfState::new();
        qp.add_timed(QP_TIMED_GL, 12, 5000);
        qp.inc_aux_kind(3);
        qp.record_sync(0, b"stream_sync", 1, 2000);
        qp.record_l2p(4096);
        let mut buf = [0u8; 2048];
        let n = qp.format_report(42, 1, 10_000_000, &mut buf);
        let s = core::str::from_utf8(&buf[..n]).unwrap();
        assert!(s.contains("[QPC-PROF pid=42]"));
        assert!(s.contains("cuGraphLaunch: cnt=1 nodes=12"));
        assert!(s.contains("stream=1("));
        assert!(s.contains("l2persist_cnt=1(max=4096)"));

        let regs = [[0u64; 8]; 7];
        let mut hbuf = [0u8; 1024];
        let hn = format_hang_diag("SYNC", &regs, &mut hbuf);
        let hs = core::str::from_utf8(&hbuf[..hn]).unwrap();
        assert!(hs.contains("[HANG SYNC] mmu_cf8=00000000"));
        assert!(hs.contains("[HANG SYNC] 100cf0:"));
    }

    #[test]
    fn host_pin_and_uva_pin_tables() {
        let mut ht = HostPinTable::new();
        let slot = ht.record(0x10000, 4096, 4096, 0, 1, true);
        assert!(slot >= 0);
        assert_eq!(ht.get_flags(0x10100), Some(1));
        let lu = ht.lookup_for_dev(0x10100, 1).unwrap();
        assert_eq!(lu.off, 0x100);
        assert_eq!(ht.commit_shadow(lu.slot, lu.base_host, 1, 0x80_0000_0000), 0x80_0000_0000);
        let mut sh = [0u64; HOST_PIN_DEVS];
        assert_eq!(ht.remove(0x10000, true, &mut sh), -1); // is_valloc=true skipped for caller_only
        assert_eq!(ht.remove(0x10000, false, &mut sh), 1);
        assert_eq!(sh[1], 0x80_0000_0000);

        let mut ut = UvaPinTable::new();
        let us = ut.find_free_slot();
        assert!(ut.insert(us as u32, 0, 0x20000, 8192, 0x90_0000_0000, 3));
        assert_eq!(ut.stream_flag_lookup(0, 0x90_0000_0010, 4), (1, 0x20010));
        assert_eq!(ut.stream_flag_lookup(0, 0x90_0000_1FFE, 4), (-1, 0));
        assert!(ut.find_portable_by_base(0x20000, 3).is_some());
        ut.remove_slot(us as u32);
        assert_eq!(ut.hi_idx(), 0);
    }

    #[test]
    fn host_arg_kmdf_fuse_and_memcpy2d_helpers() {
        assert!(host_arg_selected(b"foo@1;bar@12", b"bar", 12));
        assert!(!host_arg_selected(b"foo@1;bar@12", b"bar", 1));
        assert_eq!(parse_kmdf_index(None), -1);
        assert_eq!(parse_kmdf_index(Some(b"3")), 3);
        assert_eq!(parse_kmdf_index(Some(b"10")), -2);

        let fl = pack_fuse_read_launch(0x1000, 0x2000, 64).unwrap();
        assert_eq!(fl.prog_id, 0xFFFF);
        assert_eq!(fl.param_bytes, 20);
        let fl2 = pack_fuse_read_launch(0x1004, 0x2000, 20).unwrap();
        assert_eq!(fl2.prog_id, 0xFFFE);
        assert_eq!(fl2.param_bytes, 32);

        assert_eq!(validate_zero_memset_fuse(8, 0, 0, 64, 1, 0x1000, 65536), 256);
        assert_eq!(validate_zero_memset_fuse(8, 0, 1, 64, 1, 0x1000, 65536), 0);

        let m2 = plan_memcpy2d_host_ce(64, 8, 128, 64, true, 64 << 20);
        assert_eq!(m2.eligible, 1);
        assert_eq!(m2.host_span, 7 * 128 + 64);
        assert_eq!(m2.dev_span, 7 * 64 + 64);

        let mut rm = 0;
        let mut pl = -1;
        mem_advise_apply(1, 0, &mut rm, &mut pl);
        mem_advise_apply(3, 2, &mut rm, &mut pl);
        assert_eq!(mem_range_get_attr(1, true, rm, pl, 0, 0), 1);
        assert_eq!(mem_range_get_attr(2, true, rm, pl, 0, 0), 2);
    }
}


/* ==================== 13. Batch History Ring, W32/Peer Stats & Watch-VA Helpers ==================== */

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HistItem {
    pub pid: u32,
    pub g: [u32; 3],
    pub b: [u32; 3],
    pub regs: u32,
    pub sh: u32,
    pub lmem: u32,
    pub pb: u32,
}

#[derive(Clone, Copy)]
struct HistBatchSlot {
    tag: u32,
    n: u32,
    items: [HistItem; 32],
}

impl HistBatchSlot {
    const fn empty() -> Self {
        Self {
            tag: 0,
            n: 0,
            items: [HistItem {
                pid: 0, g: [0; 3], b: [0; 3], regs: 0, sh: 0, lmem: 0, pb: 0,
            }; 32],
        }
    }
}

pub struct HistBatchRing {
    slots: [HistBatchSlot; 4],
    next_idx: u32,
}

impl HistBatchRing {
    pub const fn new() -> Self {
        Self { slots: [HistBatchSlot::empty(); 4], next_idx: 0 }
    }

    pub fn push_batch(&mut self, tag: u32, items: &[HistItem]) {
        let idx = (self.next_idx & 3) as usize;
        self.next_idx = self.next_idx.wrapping_add(1);
        let n = items.len().min(32);
        self.slots[idx].tag = tag;
        self.slots[idx].n = n as u32;
        for i in 0..n {
            self.slots[idx].items[i] = items[i];
        }
    }

    pub fn get_slot_hdr(&self, rel: u32) -> (u32, u32) {
        let idx = (self.next_idx.wrapping_add(rel) & 3) as usize;
        (self.slots[idx].tag, self.slots[idx].n)
    }

    pub fn get_item(&self, rel: u32, k: u32) -> Option<HistItem> {
        let idx = (self.next_idx.wrapping_add(rel) & 3) as usize;
        let s = &self.slots[idx];
        if k < s.n && (k as usize) < 32 {
            Some(s.items[k as usize])
        } else {
            None
        }
    }
}

pub static HIST_BATCH: SpinLock<HistBatchRing> = SpinLock::new(HistBatchRing::new());

pub struct PeerStatsState {
    calls: [[[u64; 2]; 2]; 3],
    bytes: [[[u64; 2]; 2]; 3],
}

impl PeerStatsState {
    pub const fn new() -> Self {
        Self { calls: [[[0; 2]; 2]; 3], bytes: [[[0; 2]; 2]; 3] }
    }

    /// Record a peer copy and return `(should_log, calls, total_bytes)`.
    pub fn record(&mut self, path: u32, src: i32, dst: i32, len: u64) -> (bool, u64, u64) {
        if path >= 3 || src < 0 || src > 1 || dst < 0 || dst > 1 {
            return (false, 0, 0);
        }
        let p = path as usize;
        let s = src as usize;
        let d = dst as usize;
        let n = self.calls[p][s][d].wrapping_add(1);
        self.calls[p][s][d] = n;
        let tot = self.bytes[p][s][d].wrapping_add(len);
        self.bytes[p][s][d] = tot;
        let should_log = n <= 3 || (n & (n - 1)) == 0;
        (should_log, n, tot)
    }
}

pub static PEER_STATS: SpinLock<PeerStatsState> = SpinLock::new(PeerStatsState::new());

/// Decode fused inline copy (`0xFFFF` / `0xFFFE`) launch params and check overlap with `watch_va`.
pub fn watch_va_check_fused(
    watch_va: u64,
    prog_id: u32,
    param_bytes: u32,
    params: &[u8],
) -> Option<(u64, u64, u64)> {
    if watch_va == 0 || (prog_id != 0xFFFF && prog_id != 0xFFFE) || param_bytes < 16 || params.len() < 16 {
        return None;
    }
    let fs = read_u64_le(params, 0)?;
    let fd = read_u64_le(params, 8)?;
    let mut flen = if prog_id == 0xFFFF && param_bytes >= 20 {
        (read_u32_le(params, 16)? as u64).saturating_mul(16)
    } else if prog_id == 0xFFFE && param_bytes >= 32 {
        (read_u32_le(params, 20)? as u64).saturating_mul(read_u32_le(params, 28)? as u64)
    } else {
        0
    };
    if flen == 0 {
        flen = 1;
    }
    let w_lo = watch_va.saturating_sub(0x100);
    let w_hi = watch_va.saturating_add(0x100);
    let hit_s = fs <= w_hi && fs.saturating_add(flen) > w_lo;
    let hit_d = fd <= w_hi && fd.saturating_add(flen) > w_lo;
    if hit_s || hit_d {
        Some((fs, fd, flen))
    } else {
        None
    }
}

/// Evaluate `GCL6_NO_PEER_ACCESS` / `GCL6_ENABLE_PEER_ACCESS` override value (`-1`, `0`, `1`).
#[inline]
pub const fn parse_peer_env_override(no_peer_first: u8, en_peer_first: u8) -> i32 {
    if no_peer_first != 0 && no_peer_first != b'0' {
        0
    } else if en_peer_first == 0 {
        -1
    } else if en_peer_first == b'0' {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod track3_batch2_tests {
    use super::*;

    #[test]
    fn hist_ring_peer_stats_and_watch_fused() {
        let mut hr = HistBatchRing::new();
        let item = HistItem { pid: 7, g: [1, 2, 3], b: [64, 1, 1], regs: 32, sh: 0, lmem: 1024, pb: 24 };
        hr.push_batch(99, &[item]);
        assert_eq!(hr.get_slot_hdr(3), (99, 1));
        assert_eq!(hr.get_item(3, 0), Some(item));

        let mut ps = PeerStatsState::new();
        assert_eq!(ps.record(0, 0, 1, 4096), (true, 1, 4096));
        assert_eq!(ps.record(0, 0, 1, 4096), (true, 2, 8192));
        assert_eq!(ps.record(0, 0, 1, 4096), (true, 3, 12288));
        assert_eq!(ps.record(0, 0, 1, 4096), (true, 4, 16384));
        assert_eq!(ps.record(0, 0, 1, 4096), (false, 5, 20480));

        let mut params = [0u8; 20];
        params[0..8].copy_from_slice(&0x10000u64.to_le_bytes());
        params[8..16].copy_from_slice(&0x20000u64.to_le_bytes());
        params[16..20].copy_from_slice(&4u32.to_le_bytes());
        assert_eq!(watch_va_check_fused(0x20010, 0xFFFF, 20, &params), Some((0x10000, 0x20000, 64)));
        assert_eq!(watch_va_check_fused(0x90000, 0xFFFF, 20, &params), None);

        assert_eq!(parse_peer_env_override(b'1', 0), 0);
        assert_eq!(parse_peer_env_override(0, 0), -1);
        assert_eq!(parse_peer_env_override(0, b'1'), 1);
    }
}

/* ==================== 14. H2D/Graph-Aux/JIT-Guard & Diagnostic Formatters ==================== */

/// Select ping-pong staging chunk size for large synchronous H2D transfers.
#[inline]
pub const fn h2d_pp_chunk(byte_count: usize, ring_bank: usize) -> usize {
    let want = if byte_count <= (1usize << 20) {
        256usize << 10
    } else if byte_count <= (8usize << 20) {
        512usize << 10
    } else {
        2usize << 20
    };
    if want > ring_bank { ring_bank } else { want }
}

/// Return true if a graph aux kind==3 (H2D) node can run on the async UM path.
#[inline]
pub const fn graph_aux_async_h2d_ok(
    um_ready: bool,
    push_va: u64,
    dst: u64,
    len: u64,
    w32_on: bool,
) -> bool {
    if !um_ready || push_va == 0 || (len & 3) != 0 {
        return false;
    }
    let small_w32 = len >= 4 && len <= 256 && (dst & 3) == 0 && w32_on;
    let med_um = len >= 16 && len <= (256 * 1024) && (dst & 15) == 0;
    small_w32 || med_um
}

/// For graph aux memset nodes (kind 4=D8, 7=D16, 8=D32), return the row count `h`
/// when pitched 2D row-by-row memset is required, or `0` when a single 1D memset suffices.
#[inline]
pub const fn graph_aux_memset_2d_rows(kind: u8, h: u32, sp: u32, w: u32) -> u32 {
    if h <= 1 {
        return 0;
    }
    let elem: u64 = match kind {
        4 => 1,
        7 => 2,
        8 => 4,
        _ => return 0,
    };
    if (sp as u64) > (w as u64).saturating_mul(elem) { h } else { 0 }
}

/// Choose PTX JIT guard action: `0 = KEEP_BASE`, `1 = USE_CAND`, `2 = MIXED_REWRITE`.
#[inline]
pub const fn jit_guard_action(
    total_kernels: u32,
    accepted: u32,
    rejected: u32,
    prefer_cand: bool,
) -> u32 {
    if total_kernels > 1 && accepted > 0 && rejected > 0 {
        2
    } else if total_kernels > 0 {
        if accepted > 0 && rejected == 0 { 1 } else { 0 }
    } else if prefer_cand {
        1
    } else {
        0
    }
}

/// Check if a 64-bit word looks like a GCL6 GPU virtual address for debug dumps.
#[inline]
pub const fn is_gpu_va_range(va: u64) -> bool {
    va >= 0x0010_0000_0000 && va < 0x1000_0000_0000
}

/// Format HW_STATUS reply header words into a single diagnostic line.
pub fn format_hw_status_line(rep: &[u64; 8], out: &mut [u8]) -> usize {
    use core::fmt::Write;
    let mut w = BufWriter::new(out);
    let _ = writeln!(
        w,
        "[nvcuda]   HW_STATUS rc={} sem={} get={} put={} exc={:08x} st={:08x} taddr={:08x} tdata={:08x}",
        rep[3] as u32 as i32,
        rep[4] as u32,
        rep[4] >> 32,
        rep[5] as u32,
        rep[6] as u32,
        rep[6] >> 32,
        rep[7] as u32,
        rep[7] >> 32,
    );
    w.finish()
}

/// Format `[gcl6-prof]` summary and optional `[gcl6-prof-ops]` line into `out`.
pub fn format_prof_summary(
    vals: &[u64; 12],
    ops: &[u64],
    order: &[u32],
    out: &mut [u8],
) -> usize {
    use core::fmt::Write;
    let mut w = BufWriter::new(out);
    let _ = writeln!(
        w,
        "[gcl6-prof] kern={} graph={} p2p(um={}/kmd={}) d2h(um={}/kmd={}) h2d(um={}/kmd={}) ioctl={} ptx(jit={}/hit={}) sync={}",
        vals[0], vals[1], vals[2], vals[3], vals[4], vals[5],
        vals[6], vals[7], vals[8], vals[9], vals[10], vals[11],
    );
    if !order.is_empty() {
        let _ = write!(w, "[gcl6-prof-ops]");
        for &idx in order {
            if let Some(&v) = ops.get(idx as usize) {
                let _ = write!(w, " op{}={}", idx, v);
            }
        }
        let _ = writeln!(w);
    }
    w.finish()
}

#[cfg(test)]
mod track3_batch3_tests {
    use super::*;

    #[test]
    fn h2d_graph_aux_jit_and_formatters() {
        assert_eq!(h2d_pp_chunk(512 << 10, 4 << 20), 256 << 10);
        assert_eq!(h2d_pp_chunk(4 << 20, 4 << 20), 512 << 10);
        assert_eq!(h2d_pp_chunk(16 << 20, 4 << 20), 2 << 20);
        assert_eq!(h2d_pp_chunk(16 << 20, 1 << 20), 1 << 20);

        assert!(graph_aux_async_h2d_ok(true, 0x1000, 0x104, 64, true));
        assert!(!graph_aux_async_h2d_ok(true, 0x1000, 0x104, 64, false));
        assert!(graph_aux_async_h2d_ok(true, 0x1000, 0x100, 4096, false));
        assert!(!graph_aux_async_h2d_ok(false, 0x1000, 0x100, 4096, true));

        assert_eq!(graph_aux_memset_2d_rows(4, 8, 64, 32), 8);
        assert_eq!(graph_aux_memset_2d_rows(4, 8, 32, 32), 0);
        assert_eq!(graph_aux_memset_2d_rows(7, 4, 80, 32), 4);
        assert_eq!(graph_aux_memset_2d_rows(8, 4, 128, 32), 0);
        assert_eq!(graph_aux_memset_2d_rows(8, 4, 256, 32), 4);

        assert_eq!(jit_guard_action(4, 2, 2, false), 2);
        assert_eq!(jit_guard_action(2, 2, 0, false), 1);
        assert_eq!(jit_guard_action(2, 0, 2, true), 0);
        assert_eq!(jit_guard_action(0, 0, 0, true), 1);

        assert!(is_gpu_va_range(0x80_0000_0000));
        assert!(!is_gpu_va_range(0x1000));

        let rep = [0u64, 0, 0, 719, (2u64 << 32) | 5, 3, (0xAAu64 << 32) | 0xBB, (0xCCu64 << 32) | 0xDD];
        let mut buf = [0u8; 256];
        let n = format_hw_status_line(&rep, &mut buf);
        let s = core::str::from_utf8(&buf[..n]).unwrap();
        assert!(s.contains("HW_STATUS rc=719 sem=5 get=2 put=3 exc=000000bb st=000000aa"));

        let vals = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        let ops = [0u64, 50, 0, 20];
        let order = [1u32, 3];
        let mut pbuf = [0u8; 512];
        let pn = format_prof_summary(&vals, &ops, &order, &mut pbuf);
        let ps = core::str::from_utf8(&pbuf[..pn]).unwrap();
        assert!(ps.contains("[gcl6-prof] kern=1 graph=2"));
        assert!(ps.contains("[gcl6-prof-ops] op1=50 op3=20"));
    }
}
