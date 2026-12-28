//! Pure `no_std` CUDA VMM validation/tracking helpers and 64-byte IPC handle codecs.
//!
//! Covers:
//! - VMM granularity, alignment, range/overlap, allocation-creation, and access-flag validation
//! - Fixed-capacity pure-logic VMM reservation/handle/mapping tracker (`VmmTracker`)
//! - 64-byte `CUipcMemHandle` (`GCLIPCM1`) encode/decode with FNV-1a integrity checksum & bounds checks
//! - 64-byte `CUipcEventHandle` (`GCLIPCE1`) encode/decode with NUL-termination validation

pub const VMM_GRANULARITY: u64 = 0x20_0000; // 2 MiB universal VMM granule

pub const CUDA_SUCCESS: i32 = 0;
pub const CUDA_ERROR_INVALID_VALUE: i32 = 1;
pub const CUDA_ERROR_OUT_OF_MEMORY: i32 = 2;
pub const CUDA_ERROR_INVALID_DEVICE: i32 = 101;
pub const CUDA_ERROR_INVALID_HANDLE: i32 = 400;

pub const CU_MEM_ALLOC_GRANULARITY_MINIMUM: u32 = 0;
pub const CU_MEM_ALLOC_GRANULARITY_RECOMMENDED: u32 = 1;

pub const CU_MEM_LOCATION_TYPE_DEVICE: u32 = 1;

pub const CU_MEM_ACCESS_FLAGS_PROT_NONE: u64 = 0;
pub const CU_MEM_ACCESS_FLAGS_PROT_READ: u64 = 1;
pub const CU_MEM_ACCESS_FLAGS_PROT_READWRITE: u64 = 3;

pub const IPC_HANDLE_SIZE: usize = 64;
pub const IPC_MEM_MAGIC: u64 = 0x4743_4C49_5043_4D31; // "GCLIPCM1"
pub const IPC_EV_MAGIC: u64 = 0x4743_4C49_5043_4531; // "GCLIPCE1"
pub const IPC_EV_NAME_CAP: usize = 48;

const FNV1A64_IPC_SEED: u64 = 0xCBF2_9CE4_8422_2325 ^ 0x4743_4C5F_4950_4331;
const FNV1A64_PRIME: u64 = 0x0000_0100_0000_01B3;

/// Returns `true` if `align` is a non-zero power of two and `val` is aligned to it.
#[inline]
pub const fn vmm_is_aligned(val: u64, align: u64) -> bool {
    align != 0 && align.is_power_of_two() && (val & (align - 1)) == 0
}

/// Rounds `val` up to the next multiple of power-of-two `align`, returning `None` on overflow
/// or invalid alignment.
#[inline]
pub const fn vmm_align_up(val: u64, align: u64) -> Option<u64> {
    if align == 0 || !align.is_power_of_two() {
        return None;
    }
    let mask = align - 1;
    match val.checked_add(mask) {
        Some(v) => Some(v & !mask),
        None => None,
    }
}

/// Validates a `cuMemGetAllocationGranularity` option and returns the 2 MiB granule size.
#[inline]
pub const fn vmm_validate_granularity(option: u32) -> Option<u64> {
    match option {
        CU_MEM_ALLOC_GRANULARITY_MINIMUM | CU_MEM_ALLOC_GRANULARITY_RECOMMENDED => {
            Some(VMM_GRANULARITY)
        }
        _ => None,
    }
}

/// Validates `cuMemCreate` arguments and resolves the target device index.
///
/// Mirrors `cuMemCreate` in `gcl_nvcuda.c`:
/// - `size` must be non-zero and a multiple of `VMM_GRANULARITY` (2 MiB)
/// - `ndevs` must be `> 0`
/// - `loc_type == CU_MEM_LOCATION_TYPE_DEVICE (1)` with `0 <= loc_id < ndevs` selects `loc_id`,
///   otherwise falls back to `cur_dev` (which must be in `0..ndevs`).
#[inline]
pub const fn vmm_validate_create(
    size: u64,
    loc_type: u32,
    loc_id: i32,
    ndevs: i32,
    cur_dev: i32,
) -> Result<i32, i32> {
    if size == 0 || ndevs <= 0 || !vmm_is_aligned(size, VMM_GRANULARITY) {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }
    let dev = if loc_type == CU_MEM_LOCATION_TYPE_DEVICE && loc_id >= 0 && loc_id < ndevs {
        loc_id
    } else {
        cur_dev
    };
    if dev < 0 || dev >= ndevs {
        return Err(CUDA_ERROR_INVALID_DEVICE);
    }
    Ok(dev)
}

/// Returns `true` if `flags` is a valid CUDA `CUmemAccess_flags` protection value.
#[inline]
pub const fn vmm_validate_access_flags(flags: u64) -> bool {
    matches!(
        flags,
        CU_MEM_ACCESS_FLAGS_PROT_NONE
            | CU_MEM_ACCESS_FLAGS_PROT_READ
            | CU_MEM_ACCESS_FLAGS_PROT_READWRITE
    )
}

/// Half-open virtual address range `[base, base + size)`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct VmmRange {
    pub base: u64,
    pub size: u64,
}

impl VmmRange {
    #[inline]
    pub const fn new(base: u64, size: u64) -> Option<Self> {
        if base == 0 || size == 0 {
            return None;
        }
        if base.checked_add(size).is_none() {
            return None;
        }
        Some(Self { base, size })
    }

    #[inline]
    pub const fn end(&self) -> Option<u64> {
        self.base.checked_add(self.size)
    }

    #[inline]
    pub const fn is_granule_aligned(&self) -> bool {
        self.base != 0
            && self.size != 0
            && vmm_is_aligned(self.base, VMM_GRANULARITY)
            && vmm_is_aligned(self.size, VMM_GRANULARITY)
            && self.end().is_some()
    }

    #[inline]
    pub const fn contains(&self, other: Self) -> bool {
        let (Some(se), Some(oe)) = (self.end(), other.end()) else {
            return false;
        };
        other.base >= self.base && oe <= se
    }

    #[inline]
    pub const fn overlaps(&self, other: Self) -> bool {
        let (Some(se), Some(oe)) = (self.end(), other.end()) else {
            return false;
        };
        self.base < oe && other.base < se
    }
}

/// Lightweight pure-logic VMM mapping entry for standalone validation & tracking.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct VmmTrackMap {
    pub used: bool,
    pub range: VmmRange,
    pub handle: u64,
    pub offset: u64,
    pub access_flags: u64,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct VmmTrackHandle {
    pub used: bool,
    pub handle: u64,
    pub dev: i32,
    pub size: u64,
    pub refcount: u32,
    pub released: bool,
}

/// Fixed-capacity `no_std` VMM reservation / handle / mapping tracker.
pub struct VmmTracker<const N: usize> {
    reservations: [Option<VmmRange>; N],
    handles: [VmmTrackHandle; N],
    mappings: [VmmTrackMap; N],
    next_handle: u64,
}

impl<const N: usize> VmmTracker<N> {
    pub const fn new() -> Self {
        Self {
            reservations: [None; N],
            handles: [VmmTrackHandle {
                used: false,
                handle: 0,
                dev: 0,
                size: 0,
                refcount: 0,
                released: false,
            }; N],
            mappings: [VmmTrackMap {
                used: false,
                range: VmmRange { base: 0, size: 0 },
                handle: 0,
                offset: 0,
                access_flags: 0,
            }; N],
            next_handle: 1,
        }
    }

    pub fn reserve(&mut self, base: u64, size: u64) -> i32 {
        let Some(r) = VmmRange::new(base, size) else {
            return CUDA_ERROR_INVALID_VALUE;
        };
        if !r.is_granule_aligned() {
            return CUDA_ERROR_INVALID_VALUE;
        }
        let mut free_slot = None;
        for (i, slot) in self.reservations.iter().enumerate() {
            if let Some(existing) = slot {
                if existing.overlaps(r) {
                    return CUDA_ERROR_INVALID_VALUE;
                }
            } else if free_slot.is_none() {
                free_slot = Some(i);
            }
        }
        let Some(idx) = free_slot else {
            return CUDA_ERROR_OUT_OF_MEMORY;
        };
        self.reservations[idx] = Some(r);
        CUDA_SUCCESS
    }

    pub fn create_handle(&mut self, dev: i32, size: u64) -> Result<u64, i32> {
        if dev < 0 || size == 0 || !vmm_is_aligned(size, VMM_GRANULARITY) {
            return Err(CUDA_ERROR_INVALID_VALUE);
        }
        let Some(slot) = self.handles.iter_mut().find(|h| !h.used) else {
            return Err(CUDA_ERROR_OUT_OF_MEMORY);
        };
        let id = self.next_handle;
        self.next_handle = self.next_handle.wrapping_add(1).max(1);
        *slot = VmmTrackHandle {
            used: true,
            handle: id,
            dev,
            size,
            refcount: 1,
            released: false,
        };
        Ok(id)
    }

    pub fn map(&mut self, ptr: u64, size: u64, offset: u64, handle: u64, flags: u64) -> i32 {
        if flags != 0 {
            return CUDA_ERROR_INVALID_VALUE;
        }
        let Some(range) = VmmRange::new(ptr, size) else {
            return CUDA_ERROR_INVALID_VALUE;
        };
        if !range.is_granule_aligned() || !vmm_is_aligned(offset, VMM_GRANULARITY) {
            return CUDA_ERROR_INVALID_VALUE;
        }
        let in_res = self
            .reservations
            .iter()
            .flatten()
            .any(|res| res.contains(range));
        if !in_res {
            return CUDA_ERROR_INVALID_VALUE;
        }
        if self.mappings.iter().any(|m| m.used && m.range.overlaps(range)) {
            return CUDA_ERROR_INVALID_VALUE;
        }
        let Some(h_idx) = self
            .handles
            .iter()
            .position(|h| h.used && h.handle == handle && !h.released)
        else {
            return CUDA_ERROR_INVALID_VALUE;
        };
        let Some(end_off) = offset.checked_add(size) else {
            return CUDA_ERROR_INVALID_VALUE;
        };
        if end_off > self.handles[h_idx].size {
            return CUDA_ERROR_INVALID_VALUE;
        }
        let Some(m_slot) = self.mappings.iter_mut().find(|m| !m.used) else {
            return CUDA_ERROR_OUT_OF_MEMORY;
        };
        self.handles[h_idx].refcount = self.handles[h_idx].refcount.saturating_add(1);
        *m_slot = VmmTrackMap {
            used: true,
            range,
            handle,
            offset,
            access_flags: CU_MEM_ACCESS_FLAGS_PROT_NONE,
        };
        CUDA_SUCCESS
    }

    pub fn set_access(&mut self, ptr: u64, size: u64, flags: u64) -> i32 {
        if !vmm_validate_access_flags(flags) {
            return CUDA_ERROR_INVALID_VALUE;
        }
        let Some(range) = VmmRange::new(ptr, size) else {
            return CUDA_ERROR_INVALID_VALUE;
        };
        if !range.is_granule_aligned() {
            return CUDA_ERROR_INVALID_VALUE;
        }
        let mut matched = false;
        for m in self.mappings.iter_mut() {
            if m.used && range.contains(m.range) {
                m.access_flags = flags;
                matched = true;
            }
        }
        if matched {
            CUDA_SUCCESS
        } else {
            CUDA_ERROR_INVALID_VALUE
        }
    }

    pub fn unmap(&mut self, ptr: u64, size: u64) -> i32 {
        let Some(range) = VmmRange::new(ptr, size) else {
            return CUDA_ERROR_INVALID_VALUE;
        };
        if !range.is_granule_aligned() {
            return CUDA_ERROR_INVALID_VALUE;
        }
        let mut removed = false;
        for i in 0..N {
            if self.mappings[i].used && range.contains(self.mappings[i].range) {
                let h = self.mappings[i].handle;
                self.mappings[i].used = false;
                removed = true;
                if let Some(hs) = self.handles.iter_mut().find(|x| x.used && x.handle == h) {
                    hs.refcount = hs.refcount.saturating_sub(1);
                    if hs.refcount == 0 {
                        hs.used = false;
                    }
                }
            }
        }
        if removed {
            CUDA_SUCCESS
        } else {
            CUDA_ERROR_INVALID_VALUE
        }
    }

    pub fn release_handle(&mut self, handle: u64) -> Result<bool, i32> {
        let Some(hs) = self
            .handles
            .iter_mut()
            .find(|x| x.used && x.handle == handle && !x.released)
        else {
            return Err(CUDA_ERROR_INVALID_VALUE);
        };
        hs.released = true;
        hs.refcount = hs.refcount.saturating_sub(1);
        let freed = hs.refcount == 0;
        if freed {
            hs.used = false;
        }
        Ok(freed)
    }

    pub fn get_access(&self, ptr: u64) -> Option<u64> {
        for m in self.mappings.iter() {
            if m.used {
                if let Some(end) = m.range.end() {
                    if ptr >= m.range.base && ptr < end {
                        return Some(m.access_flags);
                    }
                }
            }
        }
        None
    }
}

// ============================================================================
// IPC 64-byte Handle Codecs & Tamper/Bounds Validation
// ============================================================================

/// Decoded payload of a 64-byte `CUipcMemHandle` (`GCLIPCM1`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct IpcMemHandleFields {
    pub token: u64,
    pub base_va: u64,
    pub offset: u64,
    pub len: u64,
    pub dev: u32,
    pub resolved_dev: i32,
}

/// Decoded payload of a 64-byte `CUipcEventHandle` (`GCLIPCE1`).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct IpcEvHandleFields {
    pub dev: u32,
    pub flags: u32,
    pub name: [u8; IPC_EV_NAME_CAP],
}

impl Default for IpcEvHandleFields {
    fn default() -> Self {
        Self {
            dev: 0,
            flags: 0,
            name: [0u8; IPC_EV_NAME_CAP],
        }
    }
}

const _: () = {
    assert!(core::mem::size_of::<IpcMemHandleFields>() == 40);
    assert!(core::mem::size_of::<IpcEvHandleFields>() == 56);
};

#[inline]
pub const fn ipc_mem_checksum(header_48: &[u8; 48]) -> u64 {
    let mut h = FNV1A64_IPC_SEED;
    let mut i = 0;
    while i < 48 {
        h ^= header_48[i] as u64;
        h = h.wrapping_mul(FNV1A64_PRIME);
        i += 1;
    }
    h
}

#[inline]
fn read_u32_le(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

#[inline]
fn read_u64_le(buf: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        buf[off],
        buf[off + 1],
        buf[off + 2],
        buf[off + 3],
        buf[off + 4],
        buf[off + 5],
        buf[off + 6],
        buf[off + 7],
    ])
}

/// Encodes a 64-byte `CUipcMemHandle` wire payload with `GCLIPCM1` magic, bounds checks,
/// and an FNV-1a 64-bit integrity checksum in bytes `[48..56]`.
///
/// Wire layout (64 bytes, little-endian):
/// - `[0..8]`   `magic`    (`0x47434C4950434D31` = `"GCLIPCM1"`)
/// - `[8..16]`  `token`    (non-zero kernel IPC export token)
/// - `[16..24]` `base_va`  (exported buffer base VA)
/// - `[24..32]` `offset`   (byte offset into buffer; `< len` when `len > 0`, `0` when `len == 0`)
/// - `[32..40]` `len`      (buffer byte length)
/// - `[40..44]` `dev`      (exporting device index)
/// - `[44..48]` `reserved` (`0`)
/// - `[48..56]` `checksum` (`ipc_mem_checksum(&raw[0..48])`)
/// - `[56..64]` `pad`      (`0`)
pub fn encode_ipc_mem_handle(
    token: u64,
    base_va: u64,
    offset: u64,
    len: u64,
    dev: u32,
) -> Result<[u8; IPC_HANDLE_SIZE], i32> {
    if token == 0 {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }
    if (len > 0 && offset >= len) || (len == 0 && offset != 0) {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }
    if base_va.checked_add(offset).is_none() {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }
    let mut raw = [0u8; IPC_HANDLE_SIZE];
    raw[0..8].copy_from_slice(&IPC_MEM_MAGIC.to_le_bytes());
    raw[8..16].copy_from_slice(&token.to_le_bytes());
    raw[16..24].copy_from_slice(&base_va.to_le_bytes());
    raw[24..32].copy_from_slice(&offset.to_le_bytes());
    raw[32..40].copy_from_slice(&len.to_le_bytes());
    raw[40..44].copy_from_slice(&dev.to_le_bytes());
    // raw[44..48] = 0 (reserved)
    let mut hdr48 = [0u8; 48];
    hdr48.copy_from_slice(&raw[0..48]);
    let csum = ipc_mem_checksum(&hdr48);
    raw[48..56].copy_from_slice(&csum.to_le_bytes());
    // raw[56..64] = 0 (pad)
    Ok(raw)
}

/// Decodes and validates a 64-byte `CUipcMemHandle`, verifying magic, non-zero token,
/// reserved/padding zero bytes, FNV-1a checksum, offset bounds, overflow safety, and target device.
pub fn decode_ipc_mem_handle(
    raw: &[u8; IPC_HANDLE_SIZE],
    ndevs: i32,
    cur_dev: i32,
) -> Result<IpcMemHandleFields, i32> {
    let magic = read_u64_le(raw, 0);
    let token = read_u64_le(raw, 8);
    let base_va = read_u64_le(raw, 16);
    let offset = read_u64_le(raw, 24);
    let len = read_u64_le(raw, 32);
    let dev = read_u32_le(raw, 40);
    let reserved = read_u32_le(raw, 44);
    let stored_csum = read_u64_le(raw, 48);
    let tail_pad = read_u64_le(raw, 56);

    if magic != IPC_MEM_MAGIC || token == 0 || reserved != 0 || tail_pad != 0 {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }
    let mut hdr48 = [0u8; 48];
    hdr48.copy_from_slice(&raw[0..48]);
    if stored_csum != ipc_mem_checksum(&hdr48) {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }
    if (len > 0 && offset >= len) || (len == 0 && offset != 0) {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }
    if base_va.checked_add(offset).is_none() {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }
    let resolved_dev = if ndevs > 0 && (dev as i64) < (ndevs as i64) {
        dev as i32
    } else {
        cur_dev
    };
    if resolved_dev < 0 || resolved_dev >= ndevs {
        return Err(CUDA_ERROR_INVALID_DEVICE);
    }
    Ok(IpcMemHandleFields {
        token,
        base_va,
        offset,
        len,
        dev,
        resolved_dev,
    })
}

/// Computes `imported_base_va + offset` after verifying `offset` is within `imported_len`
/// and does not overflow `u64`.
#[inline]
pub const fn ipc_mem_resolve_dptr(
    imported_base_va: u64,
    imported_len: u64,
    offset: u64,
) -> Option<u64> {
    if imported_base_va == 0 {
        return None;
    }
    if (imported_len > 0 && offset >= imported_len) || (imported_len == 0 && offset != 0) {
        return None;
    }
    imported_base_va.checked_add(offset)
}

/// Encodes a 64-byte `CUipcEventHandle` (`GCLIPCE1`) wire payload.
pub fn encode_ipc_ev_handle(
    dev: u32,
    flags: u32,
    name_bytes: &[u8],
) -> Result<[u8; IPC_HANDLE_SIZE], i32> {
    let nlen = name_bytes
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(name_bytes.len());
    if nlen == 0 || nlen >= IPC_EV_NAME_CAP {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }
    let mut raw = [0u8; IPC_HANDLE_SIZE];
    raw[0..8].copy_from_slice(&IPC_EV_MAGIC.to_le_bytes());
    raw[8..12].copy_from_slice(&dev.to_le_bytes());
    raw[12..16].copy_from_slice(&flags.to_le_bytes());
    raw[16..16 + nlen].copy_from_slice(&name_bytes[..nlen]);
    // raw[16 + nlen] is already 0 (NUL terminator)
    Ok(raw)
}

/// Decodes and validates a 64-byte `CUipcEventHandle` (`GCLIPCE1`) wire payload.
pub fn decode_ipc_ev_handle(raw: &[u8; IPC_HANDLE_SIZE]) -> Result<IpcEvHandleFields, i32> {
    let magic = read_u64_le(raw, 0);
    if magic != IPC_EV_MAGIC {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }
    let name_slice = &raw[16..64];
    let nul_pos = name_slice.iter().position(|&b| b == 0);
    let Some(nlen) = nul_pos else {
        return Err(CUDA_ERROR_INVALID_VALUE);
    };
    if nlen == 0 {
        return Err(CUDA_ERROR_INVALID_VALUE);
    }
    let mut out = IpcEvHandleFields {
        dev: read_u32_le(raw, 8),
        flags: read_u32_le(raw, 12),
        name: [0u8; IPC_EV_NAME_CAP],
    };
    out.name[..nlen].copy_from_slice(&name_slice[..nlen]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vmm_alignment_and_granularity() {
        assert_eq!(vmm_validate_granularity(CU_MEM_ALLOC_GRANULARITY_MINIMUM), Some(VMM_GRANULARITY));
        assert_eq!(vmm_validate_granularity(CU_MEM_ALLOC_GRANULARITY_RECOMMENDED), Some(VMM_GRANULARITY));
        assert_eq!(vmm_validate_granularity(2), None);
        assert_eq!(vmm_validate_granularity(u32::MAX), None);

        assert!(vmm_is_aligned(0, VMM_GRANULARITY));
        assert!(vmm_is_aligned(VMM_GRANULARITY * 3, VMM_GRANULARITY));
        assert!(!vmm_is_aligned(VMM_GRANULARITY + 1, VMM_GRANULARITY));
        assert!(!vmm_is_aligned(0, 0));
        assert!(!vmm_is_aligned(6, 3)); // non-power-of-two

        assert_eq!(vmm_align_up(1, VMM_GRANULARITY), Some(VMM_GRANULARITY));
        assert_eq!(vmm_align_up(VMM_GRANULARITY, VMM_GRANULARITY), Some(VMM_GRANULARITY));
        assert_eq!(vmm_align_up(VMM_GRANULARITY + 1, VMM_GRANULARITY), Some(VMM_GRANULARITY * 2));
        assert_eq!(vmm_align_up(u64::MAX, VMM_GRANULARITY), None);
        assert_eq!(vmm_align_up(16, 3), None);
    }

    #[test]
    fn vmm_create_validation_and_device_selection() {
        assert_eq!(vmm_validate_create(VMM_GRANULARITY, CU_MEM_LOCATION_TYPE_DEVICE, 1, 2, 0), Ok(1));
        assert_eq!(vmm_validate_create(VMM_GRANULARITY, 0, 5, 2, 1), Ok(1)); // fallback to cur_dev
        assert_eq!(vmm_validate_create(VMM_GRANULARITY, CU_MEM_LOCATION_TYPE_DEVICE, 9, 2, 0), Ok(0));
        assert_eq!(vmm_validate_create(0, 1, 0, 1, 0), Err(CUDA_ERROR_INVALID_VALUE));
        assert_eq!(vmm_validate_create(4096, 1, 0, 1, 0), Err(CUDA_ERROR_INVALID_VALUE));
        assert_eq!(vmm_validate_create(VMM_GRANULARITY, 1, 0, 0, 0), Err(CUDA_ERROR_INVALID_VALUE));
        assert_eq!(vmm_validate_create(VMM_GRANULARITY, 0, 0, 1, -1), Err(CUDA_ERROR_INVALID_DEVICE));
    }

    #[test]
    fn vmm_range_overlap_and_access_flags() {
        let r1 = VmmRange::new(0x80_0000_0000, VMM_GRANULARITY * 4).unwrap();
        let r2 = VmmRange::new(0x80_0000_0000 + VMM_GRANULARITY, VMM_GRANULARITY * 2).unwrap();
        let r3 = VmmRange::new(0x80_0000_0000 + VMM_GRANULARITY * 4, VMM_GRANULARITY).unwrap();
        assert!(r1.is_granule_aligned());
        assert!(r1.contains(r2));
        assert!(!r2.contains(r1));
        assert!(r1.overlaps(r2));
        assert!(!r1.overlaps(r3)); // adjacent, non-overlapping
        assert!(VmmRange::new(u64::MAX - 0x1000, 0x2000).is_none());

        assert!(vmm_validate_access_flags(CU_MEM_ACCESS_FLAGS_PROT_NONE));
        assert!(vmm_validate_access_flags(CU_MEM_ACCESS_FLAGS_PROT_READ));
        assert!(vmm_validate_access_flags(CU_MEM_ACCESS_FLAGS_PROT_READWRITE));
        assert!(!vmm_validate_access_flags(2));
        assert!(!vmm_validate_access_flags(4));
        assert!(!vmm_validate_access_flags(u64::MAX));
    }

    #[test]
    fn vmm_tracker_lifecycle_and_overlap_rejection() {
        let mut tr: VmmTracker<8> = VmmTracker::new();
        let base = 0x80_0000_0000u64;
        assert_eq!(tr.reserve(base, VMM_GRANULARITY * 2), CUDA_SUCCESS);
        // Overlapping reservation rejected
        assert_eq!(tr.reserve(base + VMM_GRANULARITY, VMM_GRANULARITY), CUDA_ERROR_INVALID_VALUE);

        let h = tr.create_handle(0, VMM_GRANULARITY * 2).unwrap();
        assert_eq!(tr.map(base, VMM_GRANULARITY, 0, h, 0), CUDA_SUCCESS);
        // Overlapping map rejected
        assert_eq!(tr.map(base, VMM_GRANULARITY, VMM_GRANULARITY, h, 0), CUDA_ERROR_INVALID_VALUE);
        // Out-of-handle-bounds map rejected
        assert_eq!(
            tr.map(base + VMM_GRANULARITY, VMM_GRANULARITY * 2, 0, h, 0),
            CUDA_ERROR_INVALID_VALUE
        );
        // Adjacent map succeeds
        assert_eq!(
            tr.map(base + VMM_GRANULARITY, VMM_GRANULARITY, VMM_GRANULARITY, h, 0),
            CUDA_SUCCESS
        );
        assert_eq!(tr.get_access(base + 128), Some(CU_MEM_ACCESS_FLAGS_PROT_NONE));
        assert_eq!(tr.set_access(base, VMM_GRANULARITY * 2, 2), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(
            tr.set_access(base, VMM_GRANULARITY * 2, CU_MEM_ACCESS_FLAGS_PROT_READWRITE),
            CUDA_SUCCESS
        );
        assert_eq!(tr.get_access(base + VMM_GRANULARITY + 64), Some(CU_MEM_ACCESS_FLAGS_PROT_READWRITE));

        // Release while mapped keeps handle alive (refcount > 0)
        assert_eq!(tr.release_handle(h), Ok(false));
        assert_eq!(tr.unmap(base, VMM_GRANULARITY * 2), CUDA_SUCCESS);
        assert_eq!(tr.get_access(base), None);
    }

    #[test]
    fn ipc_mem_handle_roundtrip_and_tamper_rejection() {
        let raw = encode_ipc_mem_handle(0xDEAD_BEEF_CAFE_1234, 0x80_4000_0000, 4096, 65536, 1)
            .expect("encode should succeed");
        let dec = decode_ipc_mem_handle(&raw, 2, 0).expect("decode should succeed");
        assert_eq!(dec.token, 0xDEAD_BEEF_CAFE_1234);
        assert_eq!(dec.base_va, 0x80_4000_0000);
        assert_eq!(dec.offset, 4096);
        assert_eq!(dec.len, 65536);
        assert_eq!(dec.dev, 1);
        assert_eq!(dec.resolved_dev, 1);
        assert_eq!(ipc_mem_resolve_dptr(0x90_0000_0000, 65536, dec.offset), Some(0x90_0000_1000));

        // Single-bit tamper in EVERY byte of the 64-byte handle must be rejected!
        for byte_idx in 0..IPC_HANDLE_SIZE {
            let mut tampered = raw;
            tampered[byte_idx] ^= 0x01;
            assert_eq!(
                decode_ipc_mem_handle(&tampered, 2, 0),
                Err(CUDA_ERROR_INVALID_VALUE),
                "tamper at byte {} was not rejected",
                byte_idx
            );
        }

        // Reject invalid encode parameters
        assert_eq!(encode_ipc_mem_handle(0, 0x1000, 0, 4096, 0), Err(CUDA_ERROR_INVALID_VALUE));
        assert_eq!(encode_ipc_mem_handle(1, 0x1000, 4096, 4096, 0), Err(CUDA_ERROR_INVALID_VALUE));
        assert_eq!(encode_ipc_mem_handle(1, 0x1000, 1, 0, 0), Err(CUDA_ERROR_INVALID_VALUE));
        assert_eq!(encode_ipc_mem_handle(1, u64::MAX - 8, 16, 64, 0), Err(CUDA_ERROR_INVALID_VALUE));

        // Device fallback when dev >= ndevs, error when no devices
        let dec_fb = decode_ipc_mem_handle(&raw, 1, 0).expect("fallback to cur_dev=0");
        assert_eq!(dec_fb.resolved_dev, 0);
        assert_eq!(decode_ipc_mem_handle(&raw, 0, 0), Err(CUDA_ERROR_INVALID_DEVICE));
    }

    #[test]
    fn ipc_ev_handle_roundtrip_and_validation() {
        let name = b"Local\\GclIpcEv_1234_1\0";
        let raw = encode_ipc_ev_handle(0, 4, name).expect("encode event handle");
        let dec = decode_ipc_ev_handle(&raw).expect("decode event handle");
        assert_eq!(dec.dev, 0);
        assert_eq!(dec.flags, 4);
        assert_eq!(&dec.name[..21], b"Local\\GclIpcEv_1234_1");
        assert_eq!(dec.name[21], 0);

        // Empty name rejected
        assert_eq!(encode_ipc_ev_handle(0, 4, b""), Err(CUDA_ERROR_INVALID_VALUE));
        assert_eq!(encode_ipc_ev_handle(0, 4, b"\0"), Err(CUDA_ERROR_INVALID_VALUE));
        // Overlong name (>= 48 bytes without NUL) rejected
        assert_eq!(encode_ipc_ev_handle(0, 4, &[b'A'; 48]), Err(CUDA_ERROR_INVALID_VALUE));

        // Bad magic rejected
        let mut bad_magic = raw;
        bad_magic[0] ^= 0xFF;
        assert_eq!(decode_ipc_ev_handle(&bad_magic), Err(CUDA_ERROR_INVALID_VALUE));

        // Missing NUL terminator rejected
        let mut no_nul = raw;
        for b in &mut no_nul[16..64] {
            *b = b'X';
        }
        assert_eq!(decode_ipc_ev_handle(&no_nul), Err(CUDA_ERROR_INVALID_VALUE));
    }
}
