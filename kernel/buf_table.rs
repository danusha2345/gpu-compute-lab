// SPDX-License-Identifier: GPL-2.0-only
//! Panic-free `no_std` buffer and UVA pin table lookup helpers for `gcl_kmdf.sys`.
//!
//! Replaces repetitive linear-scan boilerplate in `win/gcl_kmdf/driver.c` with
//! bounds-checked, overflow-safe Rust routines over byte-exact `#[repr(C)]`
//! mirrors of `GCL6_BUF` and `GCL6_UVA_PIN`.
//!
//! Exclusively uses `.get()` and checked arithmetic so
//! `rustc --cfg gcl_hardware -C panic=abort` emits zero panic symbols.

pub const GCL_BUF_NOT_FOUND: u32 = u32::MAX;
pub const GCL_UVA_MAX_MDLS: usize = 256;
pub const GCL_UVA_PAGE_BYTES: u64 = 4096;

/// Byte-exact `#[repr(C)]` mirror of `GCL6_BUF` (`win/gcl_kmdf/driver.c`).
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct BufEntry {
    pub used: u8,
    pub is_vram: u8,
    pub _pad0: [u8; 6],
    pub owner: u64,
    pub va: u64,
    pub off: u64,
    pub len: u64,
    pub chunks: u64,
    pub chunk_cpu: u64,
    pub chunk_count: u32,
    pub mapped_in_gpu: u8,
    pub is_gpu_vram: u8,
    pub is_vmm: u8,
    pub is_peer_bar1: u8,
    pub is_ipc_import: u8,
    pub _pad1: [u8; 3],
    pub ipc_slot: u32,
    pub vram_pa: u64,
    pub vram_pages: u32,
    pub _pad2: u32,
}

const _: () = {
    assert!(core::mem::size_of::<BufEntry>() == 88);
    assert!(core::mem::align_of::<BufEntry>() == 8);
    assert!(core::mem::offset_of!(BufEntry, used) == 0);
    assert!(core::mem::offset_of!(BufEntry, is_vram) == 1);
    assert!(core::mem::offset_of!(BufEntry, owner) == 8);
    assert!(core::mem::offset_of!(BufEntry, va) == 16);
    assert!(core::mem::offset_of!(BufEntry, off) == 24);
    assert!(core::mem::offset_of!(BufEntry, len) == 32);
    assert!(core::mem::offset_of!(BufEntry, chunks) == 40);
    assert!(core::mem::offset_of!(BufEntry, chunk_cpu) == 48);
    assert!(core::mem::offset_of!(BufEntry, chunk_count) == 56);
    assert!(core::mem::offset_of!(BufEntry, mapped_in_gpu) == 60);
    assert!(core::mem::offset_of!(BufEntry, is_gpu_vram) == 61);
    assert!(core::mem::offset_of!(BufEntry, is_vmm) == 62);
    assert!(core::mem::offset_of!(BufEntry, is_peer_bar1) == 63);
    assert!(core::mem::offset_of!(BufEntry, is_ipc_import) == 64);
    assert!(core::mem::offset_of!(BufEntry, ipc_slot) == 68);
    assert!(core::mem::offset_of!(BufEntry, vram_pa) == 72);
    assert!(core::mem::offset_of!(BufEntry, vram_pages) == 80);
};

/// Byte-exact `#[repr(C)]` mirror of `GCL6_UVA_PIN` (`win/gcl_kmdf/driver.c`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UvaPinEntry {
    pub used: u8,
    pub _pad0: [u8; 7],
    pub owner: u64,
    pub gpu_va_base: u64,
    pub page_count: u64,
    pub mdl_count: u32,
    pub _pad1: u32,
    pub mdls: [u64; GCL_UVA_MAX_MDLS],
}

impl Default for UvaPinEntry {
    fn default() -> Self {
        Self {
            used: 0,
            _pad0: [0; 7],
            owner: 0,
            gpu_va_base: 0,
            page_count: 0,
            mdl_count: 0,
            _pad1: 0,
            mdls: [0; GCL_UVA_MAX_MDLS],
        }
    }
}

const _: () = {
    assert!(core::mem::size_of::<UvaPinEntry>() == 2088);
    assert!(core::mem::align_of::<UvaPinEntry>() == 8);
    assert!(core::mem::offset_of!(UvaPinEntry, used) == 0);
    assert!(core::mem::offset_of!(UvaPinEntry, owner) == 8);
    assert!(core::mem::offset_of!(UvaPinEntry, gpu_va_base) == 16);
    assert!(core::mem::offset_of!(UvaPinEntry, page_count) == 24);
    assert!(core::mem::offset_of!(UvaPinEntry, mdl_count) == 32);
    assert!(core::mem::offset_of!(UvaPinEntry, mdls) == 40);
};

/// Returns the 0-based slot index for an active 1-based buffer handle.
pub fn buf_find_slot_by_handle(bufs: &[BufEntry], handle_1based: u64) -> Option<u32> {
    if handle_1based == 0 {
        return None;
    }
    let idx = usize::try_from(handle_1based - 1).ok()?;
    let entry = bufs.get(idx)?;
    if entry.used == 0 {
        return None;
    }
    let slot = u32::try_from(idx).ok()?;
    if slot == GCL_BUF_NOT_FOUND {
        return None;
    }
    Some(slot)
}

/// Returns the first unused 0-based buffer slot index.
pub fn buf_find_free_slot(bufs: &[BufEntry]) -> Option<u32> {
    let mut i = 0usize;
    while i < bufs.len() {
        if let Some(entry) = bufs.get(i) {
            if entry.used == 0 {
                let slot = u32::try_from(i).ok()?;
                return if slot == GCL_BUF_NOT_FOUND {
                    None
                } else {
                    Some(slot)
                };
            }
        }
        i += 1;
    }
    None
}

/// Returns the first active 0-based buffer slot containing `[va, va + len)`.
///
/// When `len == 0`, checks single-address containment `va in [entry.va, entry.va + entry.len)`.
/// Rejects `va == 0` and any arithmetic overflow in `va + len` or `entry.va + entry.len`.
pub fn buf_find_by_va_range(bufs: &[BufEntry], va: u64, len: u64) -> Option<u32> {
    if va == 0 {
        return None;
    }
    let req_end = va.checked_add(len)?;
    let mut i = 0usize;
    while i < bufs.len() {
        if let Some(entry) = bufs.get(i) {
            if entry.used != 0 && entry.va != 0 && entry.len != 0 {
                if let Some(entry_end) = entry.va.checked_add(entry.len) {
                    let contained = if len == 0 {
                        va >= entry.va && va < entry_end
                    } else {
                        va >= entry.va && req_end <= entry_end
                    };
                    if contained {
                        let slot = u32::try_from(i).ok()?;
                        return if slot == GCL_BUF_NOT_FOUND {
                            None
                        } else {
                            Some(slot)
                        };
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// Returns the first active 0-based UVA pin slot whose GPU VA span
/// `[gpu_va_base, gpu_va_base + page_count * 4096)` contains `va`.
pub fn uva_pin_find_by_va(pins: &[UvaPinEntry], va: u64) -> Option<u32> {
    if va == 0 {
        return None;
    }
    let mut i = 0usize;
    while i < pins.len() {
        if let Some(pin) = pins.get(i) {
            if pin.used != 0 && pin.gpu_va_base != 0 && pin.page_count != 0 {
                if let Some(span_bytes) = pin.page_count.checked_mul(GCL_UVA_PAGE_BYTES) {
                    if let Some(end) = pin.gpu_va_base.checked_add(span_bytes) {
                        if va >= pin.gpu_va_base && va < end {
                            let slot = u32::try_from(i).ok()?;
                            return if slot == GCL_BUF_NOT_FOUND {
                                None
                            } else {
                                Some(slot)
                            };
                        }
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// Returns the first unused 0-based UVA pin slot index.
pub fn uva_pin_find_free_slot(pins: &[UvaPinEntry]) -> Option<u32> {
    let mut i = 0usize;
    while i < pins.len() {
        if let Some(pin) = pins.get(i) {
            if pin.used == 0 {
                let slot = u32::try_from(i).ok()?;
                return if slot == GCL_BUF_NOT_FOUND {
                    None
                } else {
                    Some(slot)
                };
            }
        }
        i += 1;
    }
    None
}

#[inline]
unsafe fn raw_slice<'a, T>(ptr: *const T, max_entries: u32) -> Option<&'a [T]> {
    if ptr.is_null() || max_entries == 0 || max_entries == GCL_BUF_NOT_FOUND {
        return None;
    }
    let align = core::mem::align_of::<T>();
    if align > 1 && (ptr as usize) % align != 0 {
        return None;
    }
    let count = max_entries as usize;
    let total_bytes = count.checked_mul(core::mem::size_of::<T>())?;
    if total_bytes > isize::MAX as usize {
        return None;
    }
    // SAFETY: Caller supplies a valid, properly aligned array of `max_entries`
    // elements under the device lock; non-null, alignment, and byte-length
    // bounds are verified above.
    Some(unsafe { core::slice::from_raw_parts(ptr, count) })
}

// --- C ABI wrappers ---

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_buf_find_slot_by_handle(
    bufs: *const BufEntry,
    max_bufs: u32,
    handle_1based: u64,
) -> u32 {
    let Some(slice) = (unsafe { raw_slice(bufs, max_bufs) }) else {
        return GCL_BUF_NOT_FOUND;
    };
    buf_find_slot_by_handle(slice, handle_1based).unwrap_or(GCL_BUF_NOT_FOUND)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_buf_find_free_slot(
    bufs: *const BufEntry,
    max_bufs: u32,
) -> u32 {
    let Some(slice) = (unsafe { raw_slice(bufs, max_bufs) }) else {
        return GCL_BUF_NOT_FOUND;
    };
    buf_find_free_slot(slice).unwrap_or(GCL_BUF_NOT_FOUND)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_buf_find_by_va_range(
    bufs: *const BufEntry,
    max_bufs: u32,
    va: u64,
    len: u64,
) -> u32 {
    let Some(slice) = (unsafe { raw_slice(bufs, max_bufs) }) else {
        return GCL_BUF_NOT_FOUND;
    };
    buf_find_by_va_range(slice, va, len).unwrap_or(GCL_BUF_NOT_FOUND)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_uva_pin_find_by_va(
    pins: *const UvaPinEntry,
    max_pins: u32,
    va: u64,
) -> u32 {
    let Some(slice) = (unsafe { raw_slice(pins, max_pins) }) else {
        return GCL_BUF_NOT_FOUND;
    };
    uva_pin_find_by_va(slice, va).unwrap_or(GCL_BUF_NOT_FOUND)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_uva_pin_find_free_slot(
    pins: *const UvaPinEntry,
    max_pins: u32,
) -> u32 {
    let Some(slice) = (unsafe { raw_slice(pins, max_pins) }) else {
        return GCL_BUF_NOT_FOUND;
    };
    uva_pin_find_free_slot(slice).unwrap_or(GCL_BUF_NOT_FOUND)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_buf(va: u64, len: u64) -> BufEntry {
        BufEntry {
            used: 1,
            va,
            len,
            ..BufEntry::default()
        }
    }

    fn mk_pin(base: u64, pages: u64) -> UvaPinEntry {
        UvaPinEntry {
            used: 1,
            gpu_va_base: base,
            page_count: pages,
            ..UvaPinEntry::default()
        }
    }

    #[test]
    fn handle_lookup_active_inactive_and_oob() {
        let mut bufs = [BufEntry::default(); 4];
        bufs[1] = mk_buf(0x80_8000_0000, 0x10000);
        bufs[3] = mk_buf(0x80_8002_0000, 0x4000);

        assert_eq!(buf_find_slot_by_handle(&bufs, 0), None);
        assert_eq!(buf_find_slot_by_handle(&bufs, 1), None);
        assert_eq!(buf_find_slot_by_handle(&bufs, 2), Some(1));
        assert_eq!(buf_find_slot_by_handle(&bufs, 3), None);
        assert_eq!(buf_find_slot_by_handle(&bufs, 4), Some(3));
        assert_eq!(buf_find_slot_by_handle(&bufs, 5), None);
        assert_eq!(buf_find_slot_by_handle(&bufs, u64::MAX), None);
    }

    #[test]
    fn free_slot_allocation_and_full_table() {
        let mut bufs = [BufEntry::default(); 3];
        assert_eq!(buf_find_free_slot(&bufs), Some(0));

        bufs[0] = mk_buf(0x1000, 0x1000);
        assert_eq!(buf_find_free_slot(&bufs), Some(1));

        bufs[1] = mk_buf(0x2000, 0x1000);
        bufs[2] = mk_buf(0x3000, 0x1000);
        assert_eq!(buf_find_free_slot(&bufs), None);

        bufs[1].used = 0;
        assert_eq!(buf_find_free_slot(&bufs), Some(1));
        assert_eq!(buf_find_free_slot(&[]), None);
    }

    #[test]
    fn va_range_containment_and_overflow_guards() {
        let mut bufs = [BufEntry::default(); 4];
        bufs[0] = BufEntry {
            used: 0,
            va: 0x80_0000_0000,
            len: 0x10000,
            ..BufEntry::default()
        };
        bufs[1] = mk_buf(0x80_8000_0000, 0x10000);
        bufs[2] = mk_buf(u64::MAX - 0xFFF, 0x2000); // overflows entry.va + entry.len
        bufs[3] = mk_buf(0x80_9000_0000, 0x4000);

        // Exact match, subrange, end boundary
        assert_eq!(buf_find_by_va_range(&bufs, 0x80_8000_0000, 0x10000), Some(1));
        assert_eq!(buf_find_by_va_range(&bufs, 0x80_8000_1000, 0xF000), Some(1));
        assert_eq!(buf_find_by_va_range(&bufs, 0x80_8000_FFFF, 1), Some(1));
        assert_eq!(buf_find_by_va_range(&bufs, 0x80_8000_FFFF, 2), None);
        assert_eq!(buf_find_by_va_range(&bufs, 0x80_8001_0000, 1), None);

        // Zero-length single-address containment
        assert_eq!(buf_find_by_va_range(&bufs, 0x80_8000_0000, 0), Some(1));
        assert_eq!(buf_find_by_va_range(&bufs, 0x80_8000_FFFF, 0), Some(1));
        assert_eq!(buf_find_by_va_range(&bufs, 0x80_8001_0000, 0), None);

        // Unused entry skipped, overflow entry skipped, request overflow rejected
        assert_eq!(buf_find_by_va_range(&bufs, 0x80_0000_0000, 0x1000), None);
        assert_eq!(buf_find_by_va_range(&bufs, u64::MAX - 0xFFF, 0x1000), None);
        assert_eq!(buf_find_by_va_range(&bufs, u64::MAX - 0x10, 0x20), None);
        assert_eq!(buf_find_by_va_range(&bufs, 0, 0x1000), None);
        assert_eq!(buf_find_by_va_range(&bufs, 0x80_9000_2000, 0x2000), Some(3));
    }

    #[test]
    fn uva_pin_lookup_and_free_slot() {
        let mut pins = [UvaPinEntry::default(); 4];
        assert_eq!(uva_pin_find_free_slot(&pins), Some(0));

        pins[0] = mk_pin(0x80_8000_0000, 4); // 16 KiB: [0x80_8000_0000, 0x80_8000_4000)
        pins[1] = mk_pin(0x80_9000_0000, u64::MAX / 2048); // page_count * 4096 overflows
        pins[2] = mk_pin(u64::MAX - 0x1000, 2); // base + bytes overflows
        assert_eq!(uva_pin_find_free_slot(&pins), Some(3));

        assert_eq!(uva_pin_find_by_va(&pins, 0), None);
        assert_eq!(uva_pin_find_by_va(&pins, 0x80_7FFF_FFFF), None);
        assert_eq!(uva_pin_find_by_va(&pins, 0x80_8000_0000), Some(0));
        assert_eq!(uva_pin_find_by_va(&pins, 0x80_8000_3FFF), Some(0));
        assert_eq!(uva_pin_find_by_va(&pins, 0x80_8000_4000), None);
        assert_eq!(uva_pin_find_by_va(&pins, 0x80_9000_0000), None);
        assert_eq!(uva_pin_find_by_va(&pins, u64::MAX - 0x1000), None);

        pins[3] = mk_pin(0x80_A000_0000, 1);
        assert_eq!(uva_pin_find_free_slot(&pins), None);
        assert_eq!(uva_pin_find_by_va(&pins, 0x80_A000_0FFF), Some(3));
    }

    #[test]
    fn ffi_null_zero_and_roundtrip_safety() {
        let mut bufs = [BufEntry::default(); 2];
        bufs[0] = mk_buf(0x80_8000_0000, 0x2000);
        let mut pins = [UvaPinEntry::default(); 2];
        pins[1] = mk_pin(0x80_C000_0000, 2);

        unsafe {
            // Null pointers and zero / sentinel capacities
            assert_eq!(gcl_rs_buf_find_slot_by_handle(core::ptr::null(), 4, 1), GCL_BUF_NOT_FOUND);
            assert_eq!(gcl_rs_buf_find_slot_by_handle(bufs.as_ptr(), 0, 1), GCL_BUF_NOT_FOUND);
            assert_eq!(gcl_rs_buf_find_slot_by_handle(bufs.as_ptr(), u32::MAX, 1), GCL_BUF_NOT_FOUND);
            assert_eq!(gcl_rs_buf_find_free_slot(core::ptr::null(), 4), GCL_BUF_NOT_FOUND);
            assert_eq!(gcl_rs_buf_find_free_slot(bufs.as_ptr(), 0), GCL_BUF_NOT_FOUND);
            assert_eq!(gcl_rs_buf_find_by_va_range(core::ptr::null(), 4, 0x1000, 0x100), GCL_BUF_NOT_FOUND);
            assert_eq!(gcl_rs_uva_pin_find_by_va(core::ptr::null(), 4, 0x1000), GCL_BUF_NOT_FOUND);
            assert_eq!(gcl_rs_uva_pin_find_free_slot(core::ptr::null(), 4), GCL_BUF_NOT_FOUND);
            assert_eq!(gcl_rs_uva_pin_find_free_slot(pins.as_ptr(), 0), GCL_BUF_NOT_FOUND);

            // Misaligned pointer rejected safely
            let misaligned = (bufs.as_ptr() as *const u8).add(1) as *const BufEntry;
            assert_eq!(gcl_rs_buf_find_free_slot(misaligned, 1), GCL_BUF_NOT_FOUND);

            // Valid FFI calls
            assert_eq!(gcl_rs_buf_find_slot_by_handle(bufs.as_ptr(), 2, 1), 0);
            assert_eq!(gcl_rs_buf_find_slot_by_handle(bufs.as_ptr(), 2, 2), GCL_BUF_NOT_FOUND);
            assert_eq!(gcl_rs_buf_find_free_slot(bufs.as_ptr(), 2), 1);
            assert_eq!(gcl_rs_buf_find_by_va_range(bufs.as_ptr(), 2, 0x80_8000_0500, 0x1000), 0);
            assert_eq!(gcl_rs_uva_pin_find_free_slot(pins.as_ptr(), 2), 0);
            assert_eq!(gcl_rs_uva_pin_find_by_va(pins.as_ptr(), 2, 0x80_C000_1FFF), 1);
            assert_eq!(gcl_rs_uva_pin_find_by_va(pins.as_ptr(), 2, 0x80_C000_2000), GCL_BUF_NOT_FOUND);
        }
    }
}
