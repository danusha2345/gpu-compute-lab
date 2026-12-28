//! Pure `no_std` CUDA Stream & Capture State Manager (`MAX_STREAMS = 1024`).
//!
//! Replaces `gcl_drv_stream` heap allocations and inline stream state in `win/gcl_kmdf/gcl_nvcuda.c`
//! with a fixed-capacity, generation-tagged handle registry.

use core::mem::{align_of, size_of};

pub const CUDA_SUCCESS: i32 = 0;
pub const CUDA_ERROR_INVALID_VALUE: i32 = 1;
pub const CUDA_ERROR_OUT_OF_MEMORY: i32 = 2;
pub const CUDA_ERROR_INVALID_HANDLE: i32 = 400;
pub const CUDA_ERROR_STREAM_CAPTURE_UNSUPPORTED: i32 = 900;
pub const CUDA_ERROR_STREAM_CAPTURE_INVALIDATED: i32 = 901;
pub const CUDA_ERROR_STREAM_CAPTURE_MERGE: i32 = 902;
pub const CUDA_ERROR_STREAM_CAPTURE_UNMATCHED: i32 = 903;

pub const MAX_STREAMS: usize = 1024;
pub const MAX_CAPTURE_DEPS: usize = 64;
pub const STREAM_PENDING_POOL_LEN: usize = 256;

pub const CU_STREAM_DEFAULT: u32 = 0;
pub const CU_STREAM_NON_BLOCKING: u32 = 1;

pub const CU_STREAM_ATTRIBUTE_ACCESS_POLICY_WINDOW: i32 = 1;
pub const CU_STREAM_ATTRIBUTE_SYNCHRONIZATION_POLICY: i32 = 3;

pub const CAPTURE_STATE_NONE: u32 = 0;
pub const CAPTURE_STATE_ACTIVE: u32 = 1;
pub const CAPTURE_STATE_INVALIDATED: u32 = 2;

pub const CAPTURE_DEPS_SET: u32 = 0;
pub const CAPTURE_DEPS_ADD: u32 = 1;

const STREAM_HANDLE_TAG: u64 = 0x5354_0000_0000_0000;
const STREAM_SLOT_BIAS: u64 = 0x1000;
const STREAM_SLOT_MASK: u64 = 0xFFFF;
const STREAM_GEN_SHIFT: u32 = 20;

#[inline]
pub const fn is_special_stream_handle(h: u64) -> bool {
    h <= 4096
}

#[inline]
const fn encode_stream_handle(slot: usize, gen_id: u32) -> u64 {
    STREAM_HANDLE_TAG
        | (((gen_id as u64) & 0x0FFF_FFFF) << STREAM_GEN_SHIFT)
        | (((slot as u64) + STREAM_SLOT_BIAS) << 4)
}

#[inline]
const fn decode_stream_slot(h: u64) -> Option<(usize, u32)> {
    if h <= 4096 || (h & 0xF) != 0 || (h & 0xFFFF_0000_0000_0000) != STREAM_HANDLE_TAG {
        return None;
    }
    let biased = (h >> 4) & STREAM_SLOT_MASK;
    if biased < STREAM_SLOT_BIAS {
        return None;
    }
    let slot = (biased - STREAM_SLOT_BIAS) as usize;
    if slot >= MAX_STREAMS {
        return None;
    }
    let gen_id = ((h >> STREAM_GEN_SHIFT) & 0x0FFF_FFFF) as u32;
    Some((slot, gen_id))
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GclStreamInfo {
    pub handle: u64,
    pub stream_id: u64,
    pub last_tag_epoch: u64,
    pub wait_host_pending: u64,
    pub flags: u32,
    pub priority: i32,
    pub dev: i32,
    pub last_gr_tag: u32,
    pub slot_idx: u32,
    pub hp_pool_idx: u32,
    pub wr_pool_idx: u32,
    pub sync_policy: i32,
    pub capture_state: u32,
    pub _pad: u32,
    pub capture_id: u64,
}

const _: () = {
    assert!(size_of::<GclStreamInfo>() == 80);
    assert!(align_of::<GclStreamInfo>() == 8);
};

#[derive(Copy, Clone)]
pub struct StreamSlot {
    pub used: bool,
    pub destroying: bool,
    pub gen_id: u32,
    pub handle: u64,
    pub flags: u32,
    pub priority: i32,
    pub dev: i32,
    pub stream_id: u64,
    pub hp_pool_idx: u16,
    pub wr_pool_idx: u16,
    pub wait_host_pending: u64,
    pub last_gr_tag: u32,
    pub last_tag_epoch: u64,
    pub sync_policy: i32,
    pub access_policy_window: [u8; 32],
    pub capture_state: u32,
    pub capture_id: u64,
    pub capture_mode: i32,
    pub capture_deps: [u64; MAX_CAPTURE_DEPS],
    pub capture_dep_count: usize,
}

impl StreamSlot {
    pub const fn empty() -> Self {
        Self {
            used: false,
            destroying: false,
            gen_id: 0,
            handle: 0,
            flags: 0,
            priority: 0,
            dev: 0,
            stream_id: 0,
            hp_pool_idx: 0,
            wr_pool_idx: 0,
            wait_host_pending: 0,
            last_gr_tag: 0,
            last_tag_epoch: 0,
            sync_policy: 0,
            access_policy_window: [0; 32],
            capture_state: CAPTURE_STATE_NONE,
            capture_id: 0,
            capture_mode: 0,
            capture_deps: [0; MAX_CAPTURE_DEPS],
            capture_dep_count: 0,
        }
    }

    fn to_info(&self, slot_idx: usize) -> GclStreamInfo {
        GclStreamInfo {
            handle: self.handle,
            stream_id: self.stream_id,
            last_tag_epoch: self.last_tag_epoch,
            wait_host_pending: self.wait_host_pending,
            flags: self.flags,
            priority: self.priority,
            dev: self.dev,
            last_gr_tag: self.last_gr_tag,
            slot_idx: slot_idx as u32,
            hp_pool_idx: self.hp_pool_idx as u32,
            wr_pool_idx: self.wr_pool_idx as u32,
            sync_policy: self.sync_policy,
            capture_state: self.capture_state,
            _pad: 0,
            capture_id: self.capture_id,
        }
    }
}

pub struct StreamManager {
    slots: [StreamSlot; MAX_STREAMS],
    next_stream_id: u64,
    next_capture_id: u64,
}

impl StreamManager {
    pub const fn new() -> Self {
        Self {
            slots: [StreamSlot::empty(); MAX_STREAMS],
            next_stream_id: 100,
            next_capture_id: 0,
        }
    }

    pub fn clear(&mut self) {
        for s in &mut self.slots {
            *s = StreamSlot::empty();
        }
        self.next_stream_id = 100;
        self.next_capture_id = 0;
    }

    pub fn next_id(&mut self) -> u64 {
        self.next_stream_id = self.next_stream_id.wrapping_add(1);
        self.next_stream_id
    }

    pub fn next_cap_id(&mut self) -> u64 {
        self.next_capture_id = self.next_capture_id.wrapping_add(1);
        self.next_capture_id
    }

    fn lookup_mut(&mut self, h: u64) -> Option<(usize, &mut StreamSlot)> {
        let (slot, gen_id) = decode_stream_slot(h)?;
        let s = &mut self.slots[slot];
        if s.used && !s.destroying && s.gen_id == gen_id && s.handle == h {
            Some((slot, s))
        } else {
            None
        }
    }

    fn lookup_ref(&self, h: u64) -> Option<(usize, &StreamSlot)> {
        let (slot, gen_id) = decode_stream_slot(h)?;
        let s = &self.slots[slot];
        if s.used && !s.destroying && s.gen_id == gen_id && s.handle == h {
            Some((slot, s))
        } else {
            None
        }
    }

    pub fn create(&mut self, dev: i32, flags: u32, priority: i32) -> Result<GclStreamInfo, i32> {
        let (norm_flags, clamped_prio) =
            crate::ctx_stream::stream_validate_and_normalize(flags, priority)?;
        let mut free_idx = None;
        for (i, s) in self.slots.iter().enumerate() {
            if !s.used && !s.destroying {
                free_idx = Some(i);
                break;
            }
        }
        let Some(idx) = free_idx else {
            return Err(CUDA_ERROR_OUT_OF_MEMORY);
        };
        let sid = self.next_id();
        let pool_idx = (sid & ((STREAM_PENDING_POOL_LEN as u64) - 1)) as u16;
        let next_gen = self.slots[idx].gen_id.wrapping_add(1).max(1);
        let handle = encode_stream_handle(idx, next_gen);
        let slot = &mut self.slots[idx];
        *slot = StreamSlot::empty();
        slot.used = true;
        slot.gen_id = next_gen;
        slot.handle = handle;
        slot.flags = norm_flags;
        slot.priority = clamped_prio;
        slot.dev = dev;
        slot.stream_id = sid;
        slot.hp_pool_idx = pool_idx;
        slot.wr_pool_idx = pool_idx;
        Ok(slot.to_info(idx))
    }

    #[inline]
    pub fn is_valid(&self, h: u64) -> bool {
        self.lookup_ref(h).is_some()
    }

    pub fn get_info(&self, h: u64) -> Option<GclStreamInfo> {
        let (idx, s) = self.lookup_ref(h)?;
        Some(s.to_info(idx))
    }

    pub fn slot_matches_dev(&self, slot_idx: usize, dev: i32, expected_id: u64) -> bool {
        if slot_idx >= MAX_STREAMS {
            return false;
        }
        let s = &self.slots[slot_idx];
        s.used && !s.destroying && s.dev == dev && s.stream_id == expected_id
    }

    /// Marks stream as destroying and returns pending pool indices / `wait_host_pending`
    /// so C can drain host/write pending atomics outside the Rust spinlock.
    pub fn begin_destroy(&mut self, h: u64) -> Option<GclStreamInfo> {
        let (idx, s) = self.lookup_mut(h)?;
        s.destroying = true;
        Some(s.to_info(idx))
    }

    pub fn finish_destroy(&mut self, h: u64) -> bool {
        let Some((slot, gen_id)) = decode_stream_slot(h) else {
            return false;
        };
        let s = &mut self.slots[slot];
        if s.used && s.destroying && s.gen_id == gen_id && s.handle == h {
            let saved_gen = s.gen_id;
            *s = StreamSlot::empty();
            s.gen_id = saved_gen;
            true
        } else {
            false
        }
    }

    pub fn dev_or_default(&self, h: u64, cur_dev: i32) -> i32 {
        self.lookup_ref(h).map_or(cur_dev, |(_, s)| s.dev)
    }

    pub fn batch_mem_target(&self, h: u64, cur_dev: i32) -> Result<i32, i32> {
        if is_special_stream_handle(h) {
            return Ok(cur_dev);
        }
        match self.lookup_ref(h) {
            Some((_, s)) => Ok(s.dev),
            None => Err(CUDA_ERROR_INVALID_HANDLE),
        }
    }

    pub fn is_nonblocking(&self, h: u64) -> bool {
        self.lookup_ref(h)
            .is_some_and(|(_, s)| (s.flags & CU_STREAM_NON_BLOCKING) != 0)
    }

    pub fn mark_gr(&mut self, h: u64, epoch: u64, tag: u32) -> bool {
        if tag == 0 {
            return false;
        }
        let Some((_, s)) = self.lookup_mut(h) else {
            return false;
        };
        if s.last_tag_epoch != epoch
            || s.last_gr_tag == 0
            || tag.wrapping_sub(s.last_gr_tag) as i32 > 0
        {
            s.last_tag_epoch = epoch;
            s.last_gr_tag = tag;
        }
        true
    }

    pub fn set_wait_host_pending(&mut self, h: u64, ptr: u64) -> bool {
        let Some((_, s)) = self.lookup_mut(h) else {
            return false;
        };
        s.wait_host_pending = ptr;
        true
    }

    pub fn get_attribute(&self, h: u64, attr: i32, out_buf: &mut [u8]) -> i32 {
        let Some((_, s)) = self.lookup_ref(h) else {
            return CUDA_ERROR_INVALID_HANDLE;
        };
        match attr {
            CU_STREAM_ATTRIBUTE_ACCESS_POLICY_WINDOW => {
                if out_buf.len() < 32 {
                    return CUDA_ERROR_INVALID_VALUE;
                }
                out_buf[..32].copy_from_slice(&s.access_policy_window);
                CUDA_SUCCESS
            }
            CU_STREAM_ATTRIBUTE_SYNCHRONIZATION_POLICY => {
                if out_buf.len() < 4 {
                    return CUDA_ERROR_INVALID_VALUE;
                }
                out_buf[..4].copy_from_slice(&s.sync_policy.to_le_bytes());
                CUDA_SUCCESS
            }
            _ => {
                let n = out_buf.len().min(16);
                out_buf[..n].fill(0);
                CUDA_SUCCESS
            }
        }
    }

    pub fn set_attribute(&mut self, h: u64, attr: i32, val: &[u8]) -> i32 {
        let Some((_, s)) = self.lookup_mut(h) else {
            return CUDA_ERROR_INVALID_HANDLE;
        };
        match attr {
            CU_STREAM_ATTRIBUTE_ACCESS_POLICY_WINDOW => {
                if val.len() < 32 {
                    return CUDA_ERROR_INVALID_VALUE;
                }
                s.access_policy_window.copy_from_slice(&val[..32]);
                CUDA_SUCCESS
            }
            CU_STREAM_ATTRIBUTE_SYNCHRONIZATION_POLICY => {
                if val.len() < 4 {
                    return CUDA_ERROR_INVALID_VALUE;
                }
                s.sync_policy = i32::from_le_bytes([val[0], val[1], val[2], val[3]]);
                CUDA_SUCCESS
            }
            _ => CUDA_SUCCESS,
        }
    }

    pub fn copy_attributes(&mut self, dst_h: u64, src_h: u64) -> i32 {
        if !is_special_stream_handle(src_h) && self.lookup_ref(src_h).is_none() {
            return CUDA_ERROR_INVALID_HANDLE;
        }
        if !is_special_stream_handle(dst_h) && self.lookup_ref(dst_h).is_none() {
            return CUDA_ERROR_INVALID_HANDLE;
        }
        if is_special_stream_handle(dst_h) || is_special_stream_handle(src_h) || dst_h == src_h {
            return CUDA_SUCCESS;
        }
        let (apw, pol) = {
            let Some((_, src)) = self.lookup_ref(src_h) else {
                return CUDA_ERROR_INVALID_HANDLE;
            };
            (src.access_policy_window, src.sync_policy)
        };
        let Some((_, dst)) = self.lookup_mut(dst_h) else {
            return CUDA_ERROR_INVALID_HANDLE;
        };
        dst.access_policy_window = apw;
        dst.sync_policy = pol;
        CUDA_SUCCESS
    }

    pub fn begin_capture(&mut self, h: u64, mode: i32) -> Result<u64, i32> {
        if is_special_stream_handle(h) {
            return Ok(self.next_cap_id());
        }
        let cap_id = self.next_cap_id();
        let Some((_, s)) = self.lookup_mut(h) else {
            return Err(CUDA_ERROR_INVALID_HANDLE);
        };
        if s.capture_state != CAPTURE_STATE_NONE {
            return Err(CUDA_ERROR_STREAM_CAPTURE_UNSUPPORTED);
        }
        s.capture_state = CAPTURE_STATE_ACTIVE;
        s.capture_id = cap_id;
        s.capture_mode = mode;
        s.capture_dep_count = 0;
        Ok(cap_id)
    }

    pub fn end_capture(&mut self, h: u64) -> i32 {
        if is_special_stream_handle(h) {
            return CUDA_SUCCESS;
        }
        let Some((_, s)) = self.lookup_mut(h) else {
            return CUDA_ERROR_INVALID_HANDLE;
        };
        match s.capture_state {
            CAPTURE_STATE_ACTIVE => {
                s.capture_state = CAPTURE_STATE_NONE;
                s.capture_id = 0;
                s.capture_dep_count = 0;
                CUDA_SUCCESS
            }
            CAPTURE_STATE_INVALIDATED => {
                s.capture_state = CAPTURE_STATE_NONE;
                s.capture_id = 0;
                s.capture_dep_count = 0;
                CUDA_ERROR_STREAM_CAPTURE_INVALIDATED
            }
            _ => CUDA_ERROR_STREAM_CAPTURE_UNMATCHED,
        }
    }

    pub fn invalidate_capture(&mut self, h: u64) -> i32 {
        let Some((_, s)) = self.lookup_mut(h) else {
            return CUDA_ERROR_INVALID_HANDLE;
        };
        if s.capture_state == CAPTURE_STATE_ACTIVE {
            s.capture_state = CAPTURE_STATE_INVALIDATED;
        }
        CUDA_SUCCESS
    }

    pub fn get_capture_info(&self, h: u64) -> Result<(u32, u64, usize), i32> {
        if is_special_stream_handle(h) {
            return Ok((CAPTURE_STATE_NONE, 0, 0));
        }
        let Some((_, s)) = self.lookup_ref(h) else {
            return Err(CUDA_ERROR_INVALID_HANDLE);
        };
        Ok((s.capture_state, s.capture_id, s.capture_dep_count))
    }

    pub fn update_capture_deps(&mut self, h: u64, deps: &[u64], flags: u32) -> i32 {
        if flags > CAPTURE_DEPS_ADD {
            return CUDA_ERROR_INVALID_VALUE;
        }
        let Some((_, s)) = self.lookup_mut(h) else {
            return CUDA_ERROR_INVALID_HANDLE;
        };
        if s.capture_state != CAPTURE_STATE_ACTIVE {
            return CUDA_ERROR_INVALID_VALUE;
        }
        if flags == CAPTURE_DEPS_SET {
            if deps.len() > MAX_CAPTURE_DEPS {
                return CUDA_ERROR_OUT_OF_MEMORY;
            }
            s.capture_deps[..deps.len()].copy_from_slice(deps);
            s.capture_dep_count = deps.len();
        } else {
            if s.capture_dep_count + deps.len() > MAX_CAPTURE_DEPS {
                return CUDA_ERROR_OUT_OF_MEMORY;
            }
            let base = s.capture_dep_count;
            s.capture_deps[base..base + deps.len()].copy_from_slice(deps);
            s.capture_dep_count += deps.len();
        }
        CUDA_SUCCESS
    }

    pub fn get_capture_deps(&self, h: u64, out: &mut [u64]) -> Result<usize, i32> {
        let Some((_, s)) = self.lookup_ref(h) else {
            return Err(CUDA_ERROR_INVALID_HANDLE);
        };
        let n = s.capture_dep_count.min(out.len());
        out[..n].copy_from_slice(&s.capture_deps[..n]);
        Ok(s.capture_dep_count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alloc_mgr() -> Box<StreamManager> {
        let layout = core::alloc::Layout::new::<StreamManager>();
        // SAFETY: all-zero `StreamManager` is valid, then we set initial `next_stream_id`.
        let mut mgr = unsafe {
            let p = std::alloc::alloc_zeroed(layout) as *mut StreamManager;
            assert!(!p.is_null());
            Box::from_raw(p)
        };
        mgr.next_stream_id = 100;
        mgr
    }

    #[test]
    fn handle_collision_guard_and_stale_destroy() {
        let mut mgr = alloc_mgr();
        assert!(is_special_stream_handle(0));
        assert!(is_special_stream_handle(1));
        assert!(is_special_stream_handle(2));
        assert!(is_special_stream_handle(4096));
        assert!(!mgr.is_valid(0));
        assert!(!mgr.is_valid(1));
        assert!(!mgr.is_valid(2));
        assert!(!mgr.is_valid(4096));

        let info = mgr.create(1, CU_STREAM_NON_BLOCKING, -99).unwrap();
        assert!(info.handle > 4096);
        assert_eq!(info.handle & 0xF, 0);
        assert_eq!(info.dev, 1);
        assert_eq!(info.priority, -5);
        assert_eq!(info.flags, CU_STREAM_NON_BLOCKING);
        assert_eq!(info.stream_id, 101);
        assert!(mgr.is_valid(info.handle));
        assert!(mgr.is_nonblocking(info.handle));
        assert_eq!(mgr.batch_mem_target(info.handle, 0), Ok(1));
        assert_eq!(mgr.batch_mem_target(0, 2), Ok(2));

        // Begin destroy + finish destroy invalidates handle; stale handle is rejected.
        let dinfo = mgr.begin_destroy(info.handle).unwrap();
        assert_eq!(dinfo.hp_pool_idx, (101 & 255) as u32);
        assert!(!mgr.is_valid(info.handle));
        assert!(mgr.begin_destroy(info.handle).is_none());
        assert!(mgr.finish_destroy(info.handle));
        assert!(!mgr.finish_destroy(info.handle));
        assert_eq!(mgr.batch_mem_target(info.handle, 0), Err(CUDA_ERROR_INVALID_HANDLE));

        // Reusing slot generates a new generation handle that differs from the old handle.
        let info2 = mgr.create(0, 0, 10).unwrap();
        assert_eq!(info2.priority, 0);
        assert_ne!(info2.handle, info.handle);
        assert!(!mgr.is_valid(info.handle));
        assert!(mgr.is_valid(info2.handle));
    }

    #[test]
    fn attributes_tags_and_capture_state_machine() {
        let mut mgr = alloc_mgr();
        let s1 = mgr.create(0, 1, -2).unwrap();
        let s2 = mgr.create(0, 0, 0).unwrap();

        let mut apw = [0u8; 32];
        apw[0..4].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        apw[8..16].copy_from_slice(&4096u64.to_le_bytes());
        assert_eq!(mgr.set_attribute(s1.handle, CU_STREAM_ATTRIBUTE_ACCESS_POLICY_WINDOW, &apw), CUDA_SUCCESS);
        let pol = 2i32.to_le_bytes();
        assert_eq!(mgr.set_attribute(s1.handle, CU_STREAM_ATTRIBUTE_SYNCHRONIZATION_POLICY, &pol), CUDA_SUCCESS);

        assert_eq!(mgr.copy_attributes(s2.handle, s1.handle), CUDA_SUCCESS);
        let mut out_apw = [0u8; 32];
        let mut out_pol = [0u8; 4];
        assert_eq!(mgr.get_attribute(s2.handle, CU_STREAM_ATTRIBUTE_ACCESS_POLICY_WINDOW, &mut out_apw), CUDA_SUCCESS);
        assert_eq!(mgr.get_attribute(s2.handle, CU_STREAM_ATTRIBUTE_SYNCHRONIZATION_POLICY, &mut out_pol), CUDA_SUCCESS);
        assert_eq!(out_apw, apw);
        assert_eq!(i32::from_le_bytes(out_pol), 2);

        assert!(mgr.mark_gr(s1.handle, 7, 42));
        assert!(mgr.mark_gr(s1.handle, 7, 10)); // monotonic within same epoch
        assert_eq!(mgr.get_info(s1.handle).unwrap().last_gr_tag, 42);
        assert!(mgr.mark_gr(s1.handle, 8, 1)); // new epoch resets
        assert_eq!(mgr.get_info(s1.handle).unwrap().last_gr_tag, 1);

        // Capture lifecycle: NONE -> ACTIVE -> deps -> INVALIDATED -> rejected end
        let cid = mgr.begin_capture(s1.handle, 0).unwrap();
        assert!(cid > 0);
        assert_eq!(mgr.begin_capture(s1.handle, 0), Err(CUDA_ERROR_STREAM_CAPTURE_UNSUPPORTED));
        assert_eq!(mgr.update_capture_deps(s1.handle, &[11, 22], CAPTURE_DEPS_SET), CUDA_SUCCESS);
        assert_eq!(mgr.update_capture_deps(s1.handle, &[33], CAPTURE_DEPS_ADD), CUDA_SUCCESS);
        let mut deps = [0u64; 8];
        assert_eq!(mgr.get_capture_deps(s1.handle, &mut deps), Ok(3));
        assert_eq!(&deps[..3], &[11, 22, 33]);
        assert_eq!(mgr.invalidate_capture(s1.handle), CUDA_SUCCESS);
        assert_eq!(mgr.end_capture(s1.handle), CUDA_ERROR_STREAM_CAPTURE_INVALIDATED);
        assert_eq!(mgr.end_capture(s1.handle), CUDA_ERROR_STREAM_CAPTURE_UNMATCHED);
    }

    #[test]
    fn capacity_exhaustion_is_bounded() {
        let mut mgr = alloc_mgr();
        let mut handles = [0u64; MAX_STREAMS];
        for h in &mut handles {
            *h = mgr.create(0, 0, 0).unwrap().handle;
        }
        assert_eq!(mgr.create(0, 0, 0), Err(CUDA_ERROR_OUT_OF_MEMORY));
        let d = mgr.begin_destroy(handles[0]).unwrap();
        assert_eq!(d.handle, handles[0]);
        assert!(mgr.finish_destroy(handles[0]));
        assert!(mgr.create(0, 0, 0).is_ok());
    }
}
