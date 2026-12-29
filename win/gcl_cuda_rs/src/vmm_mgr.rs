//! Pure `no_std` CUDA Virtual Memory Management (VMM) State Manager.
//!
//! Extends `crate::vmm_pool` with fixed-capacity tracking of VA reservations
//! (`MAX_VMM_RESERVES = 4096`), physical allocation handles (`MAX_VMM_PHYS = 4096`),
//! active mappings (`MAX_VMM_MAPS = 8192`), deferred RW page-table transitions,
//! contiguous interval validation (`vmm_update`), and peer-unmap teardown planning.

use core::mem::{align_of, size_of};

use crate::vmm_pool::{
    CUDA_ERROR_INVALID_VALUE, CUDA_SUCCESS, VMM_GRANULARITY, validate_vmm_map,
    validate_vmm_unmap,
};

pub const CUDA_ERROR_OUT_OF_MEMORY: i32 = 2;
pub const CUDA_ERROR_INVALID_DEVICE: i32 = 101;
pub const CUDA_ERROR_NOT_SUPPORTED: i32 = 801;

pub const MAX_VMM_PHYS: usize = 4096;
pub const MAX_VMM_MAPS: usize = 8192;
pub const MAX_VMM_RESERVES: usize = 4096;

pub const CU_MEM_LOCATION_TYPE_DEVICE: u32 = 1;
pub const CU_MEM_ACCESS_FLAGS_PROT_NONE: u32 = 0;
pub const CU_MEM_ACCESS_FLAGS_PROT_READ: u32 = 1;
pub const CU_MEM_ACCESS_FLAGS_PROT_READWRITE: u32 = 3;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct VmmAccessDesc {
    pub loc_type: u32,
    pub dev_id: i32,
    pub flags: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct VmmReserveFreeInfo {
    pub dev: i32,
    pub _pad: i32,
    pub va: u64,
    pub size: u64,
    pub peer_mapped_mask: u64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct VmmPhysReleaseOut {
    pub should_free: i32,
    pub dev: i32,
    pub drv_handle: u64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct VmmUpdateStep {
    pub map_slot: u32,
    pub dev: i32,
    pub va: u64,
    pub size: u64,
    pub phys_pa_off: u64,
    pub drv_handle: u64,
    pub target_access: u32,
    pub needs_ioctl: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct VmmAllocPropsOut {
    pub alloc_type: u32,
    pub handle_types: u32,
    pub loc_type: u32,
    pub dev: u32,
}

const _: () = {
    assert!(size_of::<VmmAccessDesc>() == 12);
    assert!(align_of::<VmmAccessDesc>() == 4);
    assert!(size_of::<VmmReserveFreeInfo>() == 32);
    assert!(size_of::<VmmPhysReleaseOut>() == 16);
    assert!(size_of::<VmmUpdateStep>() == 48);
    assert!(size_of::<VmmAllocPropsOut>() == 16);
};

#[derive(Copy, Clone)]
pub struct VmmReserveSlot {
    pub used: bool,
    pub dev: i32,
    pub va: u64,
    pub size: u64,
    pub drv_handle: u32,
    pub peer_mapped_mask: u64,
}

impl VmmReserveSlot {
    pub const fn empty() -> Self {
        Self {
            used: false,
            dev: 0,
            va: 0,
            size: 0,
            drv_handle: 0,
            peer_mapped_mask: 0,
        }
    }
}

#[derive(Copy, Clone)]
pub struct VmmPhysSlot {
    pub used: bool,
    pub dev: i32,
    pub refcount: i32,
    pub drv_handle: u64,
    pub phys_pa: u64,
    pub size: u64,
    pub alloc_type: u32,
    pub handle_types: u32,
}

impl VmmPhysSlot {
    pub const fn empty() -> Self {
        Self {
            used: false,
            dev: 0,
            refcount: 0,
            drv_handle: 0,
            phys_pa: 0,
            size: 0,
            alloc_type: 0,
            handle_types: 0,
        }
    }
}

#[derive(Copy, Clone)]
pub struct VmmMapSlot {
    pub used: bool,
    pub dev: i32,
    pub phys_slot: u32,
    pub va: u64,
    pub size: u64,
    pub phys_off: u64,
    pub access_flags: u32,
}

impl VmmMapSlot {
    pub const fn empty() -> Self {
        Self {
            used: false,
            dev: 0,
            phys_slot: 0,
            va: 0,
            size: 0,
            phys_off: 0,
            access_flags: 0,
        }
    }
}

pub struct VmmManager {
    pub reserves: [VmmReserveSlot; MAX_VMM_RESERVES],
    pub phys: [VmmPhysSlot; MAX_VMM_PHYS],
    pub maps: [VmmMapSlot; MAX_VMM_MAPS],
}

impl VmmManager {
    pub const fn new() -> Self {
        Self {
            reserves: [VmmReserveSlot::empty(); MAX_VMM_RESERVES],
            phys: [VmmPhysSlot::empty(); MAX_VMM_PHYS],
            maps: [VmmMapSlot::empty(); MAX_VMM_MAPS],
        }
    }

    pub fn clear(&mut self) {
        for r in &mut self.reserves {
            *r = VmmReserveSlot::empty();
        }
        for p in &mut self.phys {
            *p = VmmPhysSlot::empty();
        }
        for m in &mut self.maps {
            *m = VmmMapSlot::empty();
        }
    }

    pub fn reserve_insert(&mut self, dev: i32, va: u64, size: u64, drv_handle: u32) -> i32 {
        if va == 0 || size == 0 {
            return CUDA_ERROR_INVALID_VALUE;
        }
        for r in &mut self.reserves {
            if !r.used {
                *r = VmmReserveSlot {
                    used: true,
                    dev,
                    va,
                    size,
                    drv_handle,
                    peer_mapped_mask: 0,
                };
                return CUDA_SUCCESS;
            }
        }
        CUDA_ERROR_OUT_OF_MEMORY
    }

    pub fn set_peer_mask_bit(&mut self, va: u64, peer_dev: i32, enable: bool) {
        if peer_dev < 0 || peer_dev >= 64 {
            return;
        }
        let bit = 1u64 << (peer_dev as u32);
        for r in &mut self.reserves {
            if r.used && r.va == va {
                if enable {
                    r.peer_mapped_mask |= bit;
                } else {
                    r.peer_mapped_mask &= !bit;
                }
                break;
            }
        }
    }

    pub fn clear_peer_bit_for_dev(&mut self, dev: i32) {
        if dev < 0 || dev >= 64 {
            return;
        }
        let bit = 1u64 << (dev as u32);
        for r in &mut self.reserves {
            if r.used {
                if r.dev == dev {
                    r.peer_mapped_mask = 0;
                } else {
                    r.peer_mapped_mask &= !bit;
                }
            }
        }
    }

    pub fn begin_free_reserve(&mut self, ptr: u64, size: u64) -> Option<VmmReserveFreeInfo> {
        let mut asz = (size.saturating_add(VMM_GRANULARITY - 1)) & !(VMM_GRANULARITY - 1);
        for r in &mut self.reserves {
            if r.used && r.va == ptr {
                if asz == 0 {
                    asz = r.size;
                }
                let info = VmmReserveFreeInfo {
                    dev: r.dev,
                    _pad: 0,
                    va: r.va,
                    size: asz,
                    peer_mapped_mask: r.peer_mapped_mask,
                };
                *r = VmmReserveSlot::empty();
                return Some(info);
            }
        }
        None
    }

    pub fn unmap_next_in_range(&mut self, dev: i32, ptr: u64, size: u64) -> Option<VmmPhysReleaseOut> {
        let end = ptr.saturating_add(size);
        for m in &mut self.maps {
            if m.used && m.dev == dev && m.va >= ptr && m.va < end {
                let ps = m.phys_slot as usize;
                *m = VmmMapSlot::empty();
                return Some(self.dec_phys_ref(ps));
            }
        }
        None
    }

    fn dec_phys_ref(&mut self, ps: usize) -> VmmPhysReleaseOut {
        if ps >= MAX_VMM_PHYS || !self.phys[ps].used {
            return VmmPhysReleaseOut::default();
        }
        self.phys[ps].refcount -= 1;
        if self.phys[ps].refcount <= 0 {
            let out = VmmPhysReleaseOut {
                should_free: 1,
                dev: self.phys[ps].dev,
                drv_handle: self.phys[ps].drv_handle,
            };
            self.phys[ps] = VmmPhysSlot::empty();
            out
        } else {
            VmmPhysReleaseOut {
                should_free: 0,
                dev: self.phys[ps].dev,
                drv_handle: 0,
            }
        }
    }

    pub fn has_phys_slot(&self) -> bool {
        self.phys.iter().any(|p| !p.used)
    }

    pub fn create_phys(
        &mut self,
        dev: i32,
        drv_handle: u64,
        phys_pa: u64,
        size: u64,
        alloc_type: u32,
        handle_types: u32,
    ) -> Result<u64, i32> {
        if size == 0 || (size & (VMM_GRANULARITY - 1)) != 0 || drv_handle == 0 {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        for (i, p) in self.phys.iter_mut().enumerate() {
            if !p.used {
                *p = VmmPhysSlot {
                    used: true,
                    dev,
                    refcount: 1,
                    drv_handle,
                    phys_pa,
                    size,
                    alloc_type,
                    handle_types,
                };
                return Ok((i as u64) + 1);
            }
        }
        Err(CUDA_ERROR_OUT_OF_MEMORY)
    }

    pub fn release_phys(&mut self, handle: u64) -> Result<VmmPhysReleaseOut, i32> {
        if handle == 0 || handle as usize > MAX_VMM_PHYS {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        let ps = (handle - 1) as usize;
        if !self.phys[ps].used {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        Ok(self.dec_phys_ref(ps))
    }

    /// Deferred RW mapping: validates reservation + non-overlap, increments `phys.refcount`,
    /// and records `access_flags = 0` without emitting `GCL6_OP_VMM_MAP`.
    pub fn map(&mut self, ptr: u64, size: u64, offset: u64, handle: u64, flags: u64) -> i32 {
        if flags != 0 || handle == 0 || handle as usize > MAX_VMM_PHYS {
            return CUDA_ERROR_INVALID_VALUE;
        }
        let ps = (handle - 1) as usize;
        let phys = self.phys[ps];
        if !phys.used {
            return CUDA_ERROR_INVALID_VALUE;
        }
        let mut reserved = false;
        for r in &self.reserves {
            if r.used
                && r.dev == phys.dev
                && validate_vmm_map(ptr, size, offset, phys.size, r.va, r.size) == CUDA_SUCCESS
            {
                reserved = true;
                break;
            }
        }
        if !reserved {
            return CUDA_ERROR_INVALID_VALUE;
        }
        let Some(ptr_end) = ptr.checked_add(size) else {
            return CUDA_ERROR_INVALID_VALUE;
        };
        let mut free_slot = None;
        for (i, m) in self.maps.iter().enumerate() {
            if !m.used {
                if free_slot.is_none() {
                    free_slot = Some(i);
                }
                continue;
            }
            let m_end = m.va.saturating_add(m.size);
            if m.va < ptr_end && m_end > ptr {
                return CUDA_ERROR_INVALID_VALUE;
            }
        }
        let Some(slot) = free_slot else {
            return CUDA_ERROR_OUT_OF_MEMORY;
        };
        self.phys[ps].refcount += 1;
        self.maps[slot] = VmmMapSlot {
            used: true,
            dev: phys.dev,
            phys_slot: ps as u32,
            va: ptr,
            size,
            phys_off: offset,
            access_flags: CU_MEM_ACCESS_FLAGS_PROT_NONE,
        };
        CUDA_SUCCESS
    }

    pub fn validate_unmap_range(&self, ptr: u64, size: u64) -> i32 {
        for r in &self.reserves {
            if r.used && validate_vmm_unmap(ptr, size, r.va, r.size) == CUDA_SUCCESS {
                return CUDA_SUCCESS;
            }
        }
        CUDA_ERROR_INVALID_VALUE
    }

    /// Validates all access descriptors and full contiguous coverage before any mutation.
    /// Rejects `PROT_READ` (`1`) with `CUDA_ERROR_NOT_SUPPORTED` and partial sub-range overlap
    /// with `CUDA_ERROR_INVALID_VALUE`. Returns `(seen_mask, rw_mask)`.
    pub fn validate_update(
        &self,
        ptr: u64,
        size: u64,
        descs: &[VmmAccessDesc],
        ndevs: i32,
        unmap: bool,
    ) -> Result<(u64, u64), i32> {
        if ptr == 0 || size == 0 || ndevs <= 0 {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        let Some(ptr_end) = ptr.checked_add(size) else {
            return Err(CUDA_ERROR_INVALID_VALUE);
        };
        if !unmap && (descs.is_empty() || descs.len() > ndevs as usize) {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        let mut seen = 0u64;
        let mut rw = 0u64;
        if !unmap {
            for d in descs {
                if d.loc_type != CU_MEM_LOCATION_TYPE_DEVICE
                    || d.dev_id < 0
                    || d.dev_id >= ndevs
                    || d.dev_id >= 64
                {
                    return Err(CUDA_ERROR_INVALID_DEVICE);
                }
                let bit = 1u64 << (d.dev_id as u32);
                if (seen & bit) != 0 {
                    return Err(CUDA_ERROR_INVALID_VALUE);
                }
                if d.flags == CU_MEM_ACCESS_FLAGS_PROT_READ {
                    return Err(CUDA_ERROR_NOT_SUPPORTED);
                }
                if d.flags != CU_MEM_ACCESS_FLAGS_PROT_NONE
                    && d.flags != CU_MEM_ACCESS_FLAGS_PROT_READWRITE
                {
                    return Err(CUDA_ERROR_INVALID_VALUE);
                }
                seen |= bit;
                if d.flags != 0 {
                    rw |= bit;
                }
            }
        }
        let mut covered = 0u64;
        for m in &self.maps {
            if !m.used {
                continue;
            }
            let m_end = m.va.saturating_add(m.size);
            if m.va >= ptr_end || m_end <= ptr {
                continue;
            }
            if m.va < ptr || m_end > ptr_end {
                return Err(CUDA_ERROR_INVALID_VALUE);
            }
            if m.dev < 0 || m.dev >= 64 {
                return Err(CUDA_ERROR_INVALID_DEVICE);
            }
            if (rw & !(1u64 << (m.dev as u32))) != 0 {
                return Err(CUDA_ERROR_INVALID_DEVICE);
            }
            covered = covered.saturating_add(m.size);
        }
        if covered != size {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        Ok((seen, rw))
    }

    pub fn pop_overlapping_peer_mask(&mut self, ptr: u64, size: u64) -> Option<VmmReserveFreeInfo> {
        let ptr_end = ptr.saturating_add(size);
        for r in &mut self.reserves {
            if r.used
                && r.peer_mapped_mask != 0
                && ptr < r.va.saturating_add(r.size)
                && ptr_end > r.va
            {
                let info = VmmReserveFreeInfo {
                    dev: r.dev,
                    _pad: 0,
                    va: r.va,
                    size: r.size,
                    peer_mapped_mask: r.peer_mapped_mask,
                };
                r.peer_mapped_mask = 0;
                return Some(info);
            }
        }
        None
    }

    pub fn next_update_op(
        &self,
        ptr: u64,
        size: u64,
        seen: u64,
        rw: u64,
        unmap: bool,
        cursor: &mut usize,
    ) -> Option<VmmUpdateStep> {
        let ptr_end = ptr.saturating_add(size);
        let mut i = *cursor;
        while i < MAX_VMM_MAPS {
            let m = &self.maps[i];
            i += 1;
            if !m.used || m.va < ptr || m.va >= ptr_end {
                continue;
            }
            if !unmap && (m.dev < 0 || m.dev >= 64 || (seen & (1u64 << (m.dev as u32))) == 0) {
                continue;
            }
            let target_access = if rw != 0 {
                CU_MEM_ACCESS_FLAGS_PROT_READWRITE
            } else {
                CU_MEM_ACCESS_FLAGS_PROT_NONE
            };
            let needs_ioctl = m.access_flags != target_access;
            let ps = m.phys_slot as usize;
            let (phys_pa_off, drv_handle) = if ps < MAX_VMM_PHYS && self.phys[ps].used {
                (self.phys[ps].phys_pa.wrapping_add(m.phys_off), self.phys[ps].drv_handle)
            } else {
                (0, 0)
            };
            *cursor = i;
            return Some(VmmUpdateStep {
                map_slot: (i - 1) as u32,
                dev: m.dev,
                va: m.va,
                size: m.size,
                phys_pa_off,
                drv_handle,
                target_access,
                needs_ioctl: i32::from(needs_ioctl),
            });
        }
        *cursor = MAX_VMM_MAPS;
        None
    }

    pub fn commit_update_op(
        &mut self,
        map_slot: u32,
        target_access: u32,
        unmap: bool,
    ) -> VmmPhysReleaseOut {
        let idx = map_slot as usize;
        if idx >= MAX_VMM_MAPS || !self.maps[idx].used {
            return VmmPhysReleaseOut::default();
        }
        self.maps[idx].access_flags = target_access;
        if unmap {
            let ps = self.maps[idx].phys_slot as usize;
            self.maps[idx] = VmmMapSlot::empty();
            return self.dec_phys_ref(ps);
        }
        VmmPhysReleaseOut::default()
    }

    pub fn get_access(&self, ptr: u64, loc_type: u32, loc_dev: i32, ndevs: i32) -> Result<u64, i32> {
        if ptr == 0 {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        if loc_type != CU_MEM_LOCATION_TYPE_DEVICE || loc_dev < 0 || loc_dev >= ndevs {
            return Err(CUDA_ERROR_INVALID_DEVICE);
        }
        for m in &self.maps {
            if m.used && ptr >= m.va && ptr - m.va < m.size {
                return Ok(if loc_dev == m.dev {
                    m.access_flags as u64
                } else {
                    0
                });
            }
        }
        Err(CUDA_ERROR_INVALID_VALUE)
    }

    pub fn retain_alloc_handle(&mut self, va: u64) -> Result<u64, i32> {
        if va == 0 {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        for m in &self.maps {
            if m.used && va >= m.va && va < m.va.saturating_add(m.size) {
                let ps = m.phys_slot as usize;
                if ps < MAX_VMM_PHYS && self.phys[ps].used {
                    self.phys[ps].refcount += 1;
                    return Ok((ps as u64) + 1);
                }
            }
        }
        Err(CUDA_ERROR_INVALID_VALUE)
    }

    pub fn get_alloc_props(&self, handle: u64) -> Result<VmmAllocPropsOut, i32> {
        if handle == 0 || handle as usize > MAX_VMM_PHYS {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        let ps = (handle - 1) as usize;
        let p = &self.phys[ps];
        if !p.used {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        Ok(VmmAllocPropsOut {
            alloc_type: if p.alloc_type != 0 { p.alloc_type } else { 1 },
            handle_types: p.handle_types,
            loc_type: CU_MEM_LOCATION_TYPE_DEVICE,
            dev: p.dev as u32,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB2: u64 = VMM_GRANULARITY;
    const BASE: u64 = 0x80_0000_0000;

    fn alloc_mgr() -> Box<VmmManager> {
        let layout = core::alloc::Layout::new::<VmmManager>();
        // SAFETY: all-zero `VmmManager` is valid (empty slots).
        unsafe {
            let p = std::alloc::alloc_zeroed(layout) as *mut VmmManager;
            assert!(!p.is_null());
            Box::from_raw(p)
        }
    }

    #[test]
    fn deferred_map_set_access_partial_overlap_and_prot_read() {
        let mut mgr = alloc_mgr();
        assert_eq!(mgr.reserve_insert(0, BASE, 4 * MIB2, 10), CUDA_SUCCESS);
        let h1 = mgr.create_phys(0, 100, 0x1_0000_0000, 2 * MIB2, 1, 2).unwrap();
        let h2 = mgr.create_phys(0, 101, 0x1_0020_0000, 2 * MIB2, 1, 0).unwrap();

        assert_eq!(mgr.map(BASE, 2 * MIB2, 0, h1, 0), CUDA_SUCCESS);
        assert_eq!(mgr.map(BASE + 2 * MIB2, 2 * MIB2, 0, h2, 0), CUDA_SUCCESS);
        // Overlap rejected
        assert_eq!(mgr.map(BASE + MIB2, MIB2, 0, h1, 0), CUDA_ERROR_INVALID_VALUE);
        // Fresh mapping has access_flags == 0 (deferred RW)
        assert_eq!(mgr.get_access(BASE, 1, 0, 2), Ok(0));
        assert_eq!(mgr.get_access(BASE, 1, 1, 2), Ok(0));

        // PROT_READ rejected with CUDA_ERROR_NOT_SUPPORTED
        let d_ro = [VmmAccessDesc { loc_type: 1, dev_id: 0, flags: 1 }];
        assert_eq!(
            mgr.validate_update(BASE, 4 * MIB2, &d_ro, 2, false),
            Err(CUDA_ERROR_NOT_SUPPORTED)
        );
        // Partial sub-range overlap rejected
        let d_rw = [VmmAccessDesc { loc_type: 1, dev_id: 0, flags: 3 }];
        assert_eq!(
            mgr.validate_update(BASE, MIB2, &d_rw, 2, false),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
        // Gap / uncovered tail rejected (`covered != size`)
        assert_eq!(
            mgr.validate_update(BASE, 5 * MIB2, &d_rw, 2, false),
            Err(CUDA_ERROR_INVALID_VALUE)
        );
        // Granting RW from another device that doesn't own the mapping rejected
        let d_peer_rw = [VmmAccessDesc { loc_type: 1, dev_id: 1, flags: 3 }];
        assert_eq!(
            mgr.validate_update(BASE, 4 * MIB2, &d_peer_rw, 2, false),
            Err(CUDA_ERROR_INVALID_DEVICE)
        );

        // Valid contiguous setAccess -> steps emit GCL6_OP_VMM_MAP (target_access=3, needs_ioctl=1)
        let (seen, rw) = mgr.validate_update(BASE, 4 * MIB2, &d_rw, 2, false).unwrap();
        let mut cursor = 0;
        let mut steps = 0;
        while let Some(st) = mgr.next_update_op(BASE, 4 * MIB2, seen, rw, false, &mut cursor) {
            assert_eq!(st.target_access, 3);
            assert_eq!(st.needs_ioctl, 1);
            assert!(st.drv_handle == 100 || st.drv_handle == 101);
            let rel = mgr.commit_update_op(st.map_slot, st.target_access, false);
            assert_eq!(rel.should_free, 0);
            steps += 1;
        }
        assert_eq!(steps, 2);
        assert_eq!(mgr.get_access(BASE, 1, 0, 2), Ok(3));
        assert_eq!(mgr.get_access(BASE + 2 * MIB2, 1, 0, 2), Ok(3));

        // Retain & get_alloc_props
        let ret_h = mgr.retain_alloc_handle(BASE + MIB2).unwrap();
        assert_eq!(ret_h, h1);
        assert_eq!(
            mgr.get_alloc_props(h1),
            Ok(VmmAllocPropsOut { alloc_type: 1, handle_types: 2, loc_type: 1, dev: 0 })
        );
        // Release twice: still alive due to mapping refcount
        assert_eq!(mgr.release_phys(h1).unwrap().should_free, 0);
        assert_eq!(mgr.release_phys(h1).unwrap().should_free, 0);

        // Unmap tears down peer mask and releases phys when refcount reaches 0
        mgr.set_peer_mask_bit(BASE, 1, true);
        assert_eq!(mgr.validate_unmap_range(BASE, 4 * MIB2), CUDA_SUCCESS);
        let (useen, urw) = mgr.validate_update(BASE, 4 * MIB2, &[], 2, true).unwrap();
        let pinfo = mgr.pop_overlapping_peer_mask(BASE, 4 * MIB2).unwrap();
        assert_eq!(pinfo.peer_mapped_mask, 2);
        assert_eq!(pinfo.dev, 0);

        let mut ucursor = 0;
        let mut freed_handles = [0u64; 2];
        let mut fn_idx = 0;
        while let Some(st) = mgr.next_update_op(BASE, 4 * MIB2, useen, urw, true, &mut ucursor) {
            assert_eq!(st.target_access, 0);
            assert_eq!(st.needs_ioctl, 1);
            let rel = mgr.commit_update_op(st.map_slot, st.target_access, true);
            if rel.should_free != 0 {
                freed_handles[fn_idx] = rel.drv_handle;
                fn_idx += 1;
            }
        }
        assert_eq!(fn_idx, 1); // h1 freed (refcount hit 0), h2 still held by initial refcount=1
        assert_eq!(freed_handles[0], 100);
        assert_eq!(mgr.release_phys(h2).unwrap(), VmmPhysReleaseOut { should_free: 1, dev: 0, drv_handle: 101 });
    }

    #[test]
    fn address_free_tears_down_peers_and_mappings() {
        let mut mgr = alloc_mgr();
        assert_eq!(mgr.reserve_insert(1, BASE, 2 * MIB2, 55), CUDA_SUCCESS);
        let h = mgr.create_phys(1, 200, 0x2_0000_0000, 2 * MIB2, 1, 0).unwrap();
        assert_eq!(mgr.map(BASE, 2 * MIB2, 0, h, 0), CUDA_SUCCESS);
        assert_eq!(mgr.release_phys(h).unwrap().should_free, 0);
        mgr.set_peer_mask_bit(BASE, 0, true);

        let info = mgr.begin_free_reserve(BASE, 0).unwrap();
        assert_eq!(info.dev, 1);
        assert_eq!(info.size, 2 * MIB2);
        assert_eq!(info.peer_mapped_mask, 1);

        let rel = mgr.unmap_next_in_range(info.dev, info.va, info.size).unwrap();
        assert_eq!(rel, VmmPhysReleaseOut { should_free: 1, dev: 1, drv_handle: 200 });
        assert!(mgr.unmap_next_in_range(info.dev, info.va, info.size).is_none());
    }
}
