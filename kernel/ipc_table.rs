// SPDX-License-Identifier: GPL-2.0-only
//! Panic-free `no_std` IPC handle table state machine for `gcl_kmdf.sys`.
//!
//! Manages slot allocation, token generation (`"GCLI"` magic prefix),
//! duplicate-export reuse, import refcounting, and owner-freed deferred
//! VRAM release. WDF spinlock and `WDFFILEOBJECT` ownership stay in `driver.c`.
//!
//! Exclusively uses `.get()` / `.get_mut()` and checked/saturating/wrapping
//! arithmetic so `rustc --cfg gcl_hardware -C panic=abort` emits zero panic symbols.

pub const GCL_IPC_MAGIC_HI: u64 = 0x4743_4C49u64 << 32;

pub const GCL_IPC_OK: u32 = 0;
pub const GCL_IPC_ERR_INVALID: u32 = 1;
pub const GCL_IPC_ERR_FULL: u32 = 2;
pub const GCL_IPC_ERR_NOT_FOUND: u32 = 3;

/// Byte-exact `#[repr(C)]` mirror of `GCL6_IPC_ENTRY` (`win/gcl_kmdf/driver.c`).
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct IpcEntry {
    pub used: u8,
    pub owner_freed: u8,
    pub _pad: [u8; 6],
    pub token: u64,
    pub va: u64,
    pub len: u64,
    pub vram_pa: u64,
    pub vram_pages: u32,
    pub ref_count: u32,
}

const _: () = {
    assert!(core::mem::size_of::<IpcEntry>() == 48);
    assert!(core::mem::align_of::<IpcEntry>() == 8);
    assert!(core::mem::offset_of!(IpcEntry, used) == 0);
    assert!(core::mem::offset_of!(IpcEntry, owner_freed) == 1);
    assert!(core::mem::offset_of!(IpcEntry, token) == 8);
    assert!(core::mem::offset_of!(IpcEntry, va) == 16);
    assert!(core::mem::offset_of!(IpcEntry, len) == 24);
    assert!(core::mem::offset_of!(IpcEntry, vram_pa) == 32);
    assert!(core::mem::offset_of!(IpcEntry, vram_pages) == 40);
    assert!(core::mem::offset_of!(IpcEntry, ref_count) == 44);
};

/// Result returned by `gcl_rs_ipc_export` and `gcl_rs_ipc_import`.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct IpcSlotInfo {
    pub slot_1based: u32,
    pub vram_pages: u32,
    pub token: u64,
    pub va: u64,
    pub len: u64,
    pub vram_pa: u64,
}

const _: () = {
    assert!(core::mem::size_of::<IpcSlotInfo>() == 40);
    assert!(core::mem::align_of::<IpcSlotInfo>() == 8);
};

/// Deferred VRAM release decision returned by `gcl_rs_ipc_close` and
/// `gcl_rs_ipc_owner_free`.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct IpcFreeAction {
    pub should_free_vram: u32,
    pub vram_pages: u32,
    pub va: u64,
    pub vram_pa: u64,
}

const _: () = {
    assert!(core::mem::size_of::<IpcFreeAction>() == 24);
    assert!(core::mem::align_of::<IpcFreeAction>() == 8);
};

/// Exports a GPU VRAM buffer into `table` (reusing `existing_slot_1based` if active).
pub fn ipc_export(
    table: &mut [IpcEntry],
    next_token: &mut u64,
    existing_slot_1based: u32,
    va: u64,
    len: u64,
    vram_pa: u64,
    vram_pages: u32,
) -> Result<IpcSlotInfo, u32> {
    if table.is_empty() || va == 0 || vram_pages == 0 {
        return Err(GCL_IPC_ERR_INVALID);
    }

    if existing_slot_1based >= 1 {
        let idx = (existing_slot_1based - 1) as usize;
        if let Some(entry) = table.get(idx) {
            if entry.used != 0 {
                return Ok(IpcSlotInfo {
                    slot_1based: existing_slot_1based,
                    vram_pages: entry.vram_pages,
                    token: entry.token,
                    va: entry.va,
                    len: entry.len,
                    vram_pa: entry.vram_pa,
                });
            }
        }
    }

    let mut s = 0usize;
    while s < table.len() {
        if let Some(entry) = table.get_mut(s) {
            if entry.used == 0 {
                let seq = next_token.wrapping_add(1);
                *next_token = seq;
                let token = GCL_IPC_MAGIC_HI | (seq & 0xFFFF_FFFFu64);
                *entry = IpcEntry {
                    used: 1,
                    owner_freed: 0,
                    _pad: [0; 6],
                    token,
                    va,
                    len,
                    vram_pa,
                    vram_pages,
                    ref_count: 0,
                };
                return Ok(IpcSlotInfo {
                    slot_1based: (s as u32).saturating_add(1),
                    vram_pages,
                    token,
                    va,
                    len,
                    vram_pa,
                });
            }
        }
        s += 1;
    }

    Err(GCL_IPC_ERR_FULL)
}

/// Imports an active IPC entry by `token`, incrementing its `ref_count`.
pub fn ipc_import(table: &mut [IpcEntry], token: u64) -> Result<IpcSlotInfo, u32> {
    if table.is_empty() || token == 0 {
        return Err(GCL_IPC_ERR_INVALID);
    }

    let mut s = 0usize;
    while s < table.len() {
        if let Some(entry) = table.get_mut(s) {
            if entry.used != 0 && entry.token == token {
                let Some(next_rc) = entry.ref_count.checked_add(1) else {
                    return Err(GCL_IPC_ERR_FULL);
                };
                entry.ref_count = next_rc;
                return Ok(IpcSlotInfo {
                    slot_1based: (s as u32).saturating_add(1),
                    vram_pages: entry.vram_pages,
                    token: entry.token,
                    va: entry.va,
                    len: entry.len,
                    vram_pa: entry.vram_pa,
                });
            }
        }
        s += 1;
    }

    Err(GCL_IPC_ERR_NOT_FOUND)
}

/// Closes one importer reference on `slot_1based`.
///
/// If the owner has already freed the buffer and `ref_count` reaches 0, the
/// entry is cleared and `should_free_vram = 1` with the entry's VRAM metadata.
pub fn ipc_close(table: &mut [IpcEntry], slot_1based: u32) -> (u32, IpcFreeAction) {
    let mut act = IpcFreeAction::default();
    if table.is_empty() || slot_1based == 0 {
        return (GCL_IPC_ERR_INVALID, act);
    }
    let idx = (slot_1based - 1) as usize;
    let Some(entry) = table.get_mut(idx) else {
        return (GCL_IPC_ERR_INVALID, act);
    };
    if entry.used == 0 {
        return (GCL_IPC_ERR_NOT_FOUND, act);
    }
    entry.ref_count = entry.ref_count.saturating_sub(1);
    if entry.owner_freed != 0 && entry.ref_count == 0 {
        act = IpcFreeAction {
            should_free_vram: 1,
            vram_pages: entry.vram_pages,
            va: entry.va,
            vram_pa: entry.vram_pa,
        };
        *entry = IpcEntry::default();
    }
    (GCL_IPC_OK, act)
}

/// Handles the owning buffer being freed (`GCL6_OP_FREE` or file cleanup).
///
/// - If active importers remain (`ref_count > 0`), marks `owner_freed = 1`
///   and returns `should_free_vram = 0` (deferred until the last importer closes).
/// - If `ref_count == 0`, clears the entry and returns `should_free_vram = 1`.
/// - If the slot is invalid or already unused, returns `should_free_vram = 1`
///   so the caller still releases its own VRAM.
pub fn ipc_owner_free(table: &mut [IpcEntry], slot_1based: u32) -> (u32, IpcFreeAction) {
    let mut act = IpcFreeAction {
        should_free_vram: 1,
        vram_pages: 0,
        va: 0,
        vram_pa: 0,
    };
    if table.is_empty() || slot_1based == 0 {
        return (GCL_IPC_ERR_INVALID, act);
    }
    let idx = (slot_1based - 1) as usize;
    let Some(entry) = table.get_mut(idx) else {
        return (GCL_IPC_ERR_INVALID, act);
    };
    if entry.used == 0 {
        return (GCL_IPC_ERR_NOT_FOUND, act);
    }
    if entry.ref_count > 0 {
        entry.owner_freed = 1;
        act.should_free_vram = 0;
    } else {
        act = IpcFreeAction {
            should_free_vram: 1,
            vram_pages: entry.vram_pages,
            va: entry.va,
            vram_pa: entry.vram_pa,
        };
        *entry = IpcEntry::default();
    }
    (GCL_IPC_OK, act)
}

// --- C ABI wrappers ---

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ipc_export(
    table: *mut IpcEntry,
    max_slots: u32,
    io_next_token: *mut u64,
    existing_slot_1based: u32,
    va: u64,
    len: u64,
    vram_pa: u64,
    vram_pages: u32,
    out_info: *mut IpcSlotInfo,
) -> u32 {
    if table.is_null()
        || !table.is_aligned()
        || max_slots == 0
        || io_next_token.is_null()
        || !io_next_token.is_aligned()
        || out_info.is_null()
        || !out_info.is_aligned()
    {
        return GCL_IPC_ERR_INVALID;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(table, max_slots as usize) };
    let mut next_tok = unsafe { io_next_token.read() };
    match ipc_export(
        slice,
        &mut next_tok,
        existing_slot_1based,
        va,
        len,
        vram_pa,
        vram_pages,
    ) {
        Ok(info) => {
            unsafe {
                io_next_token.write(next_tok);
                out_info.write(info);
            }
            GCL_IPC_OK
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ipc_import(
    table: *mut IpcEntry,
    max_slots: u32,
    token: u64,
    out_info: *mut IpcSlotInfo,
) -> u32 {
    if table.is_null()
        || !table.is_aligned()
        || max_slots == 0
        || out_info.is_null()
        || !out_info.is_aligned()
    {
        return GCL_IPC_ERR_INVALID;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(table, max_slots as usize) };
    match ipc_import(slice, token) {
        Ok(info) => {
            unsafe {
                out_info.write(info);
            }
            GCL_IPC_OK
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ipc_close(
    table: *mut IpcEntry,
    max_slots: u32,
    slot_1based: u32,
    out_action: *mut IpcFreeAction,
) -> u32 {
    if table.is_null()
        || !table.is_aligned()
        || max_slots == 0
        || out_action.is_null()
        || !out_action.is_aligned()
    {
        if !out_action.is_null() && out_action.is_aligned() {
            unsafe {
                out_action.write(IpcFreeAction::default());
            }
        }
        return GCL_IPC_ERR_INVALID;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(table, max_slots as usize) };
    let (rc, act) = ipc_close(slice, slot_1based);
    unsafe {
        out_action.write(act);
    }
    rc
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_ipc_owner_free(
    table: *mut IpcEntry,
    max_slots: u32,
    slot_1based: u32,
    out_action: *mut IpcFreeAction,
) -> u32 {
    if table.is_null()
        || !table.is_aligned()
        || max_slots == 0
        || out_action.is_null()
        || !out_action.is_aligned()
    {
        if !out_action.is_null() && out_action.is_aligned() {
            unsafe {
                out_action.write(IpcFreeAction {
                    should_free_vram: 1,
                    vram_pages: 0,
                    va: 0,
                    vram_pa: 0,
                });
            }
        }
        return GCL_IPC_ERR_INVALID;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(table, max_slots as usize) };
    let (rc, act) = ipc_owner_free(slice, slot_1based);
    unsafe {
        out_action.write(act);
    }
    rc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_and_duplicate_reuse() {
        let mut table = [IpcEntry::default(); 4];
        let mut next_tok = 0u64;

        let info1 = ipc_export(
            &mut table,
            &mut next_tok,
            0,
            0x80_8000_0000,
            0x20_0000,
            0x1_0000_0000,
            512,
        )
        .expect("first export");
        assert_eq!(info1.slot_1based, 1);
        assert_eq!(info1.token, GCL_IPC_MAGIC_HI | 1);
        assert_eq!(info1.va, 0x80_8000_0000);
        assert_eq!(info1.len, 0x20_0000);
        assert_eq!(info1.vram_pa, 0x1_0000_0000);
        assert_eq!(info1.vram_pages, 512);
        assert_eq!(next_tok, 1);
        assert_eq!(table[0].used, 1);
        assert_eq!(table[0].owner_freed, 0);
        assert_eq!(table[0].ref_count, 0);

        // Duplicate export on same slot reuses existing token without incrementing next_tok
        let info2 = ipc_export(
            &mut table,
            &mut next_tok,
            info1.slot_1based,
            0x80_8000_0000,
            0x20_0000,
            0x1_0000_0000,
            512,
        )
        .expect("duplicate export");
        assert_eq!(info2, info1);
        assert_eq!(next_tok, 1);
        assert_eq!(table[1].used, 0);
    }

    #[test]
    fn import_and_refcount_decrement() {
        let mut table = [IpcEntry::default(); 4];
        let mut next_tok = 9u64;

        let exp = ipc_export(
            &mut table,
            &mut next_tok,
            0,
            0x80_9000_0000,
            0x10_0000,
            0x2_0000_0000,
            256,
        )
        .unwrap();
        assert_eq!(exp.token, GCL_IPC_MAGIC_HI | 10);

        let imp1 = ipc_import(&mut table, exp.token).expect("import 1");
        let imp2 = ipc_import(&mut table, exp.token).expect("import 2");
        assert_eq!(imp1, exp);
        assert_eq!(imp2, exp);
        assert_eq!(table[0].ref_count, 2);

        // Close first importer: owner still alive, no VRAM free
        let (rc1, act1) = ipc_close(&mut table, imp1.slot_1based);
        assert_eq!(rc1, GCL_IPC_OK);
        assert_eq!(act1.should_free_vram, 0);
        assert_eq!(table[0].ref_count, 1);
        assert_eq!(table[0].used, 1);

        // Close second importer: owner still alive, no VRAM free, slot remains valid
        let (rc2, act2) = ipc_close(&mut table, imp2.slot_1based);
        assert_eq!(rc2, GCL_IPC_OK);
        assert_eq!(act2.should_free_vram, 0);
        assert_eq!(table[0].ref_count, 0);
        assert_eq!(table[0].used, 1);

        // Owner now frees with ref_count == 0 -> immediate free & slot cleared
        let (rc3, act3) = ipc_owner_free(&mut table, exp.slot_1based);
        assert_eq!(rc3, GCL_IPC_OK);
        assert_eq!(act3.should_free_vram, 1);
        assert_eq!(act3.va, 0x80_9000_0000);
        assert_eq!(act3.vram_pa, 0x2_0000_0000);
        assert_eq!(act3.vram_pages, 256);
        assert_eq!(table[0].used, 0);
    }

    #[test]
    fn owner_freed_while_imported_defers_free_until_last_close() {
        let mut table = [IpcEntry::default(); 4];
        let mut next_tok = 0u64;

        let exp = ipc_export(
            &mut table,
            &mut next_tok,
            0,
            0x81_0000_0000,
            0x40_0000,
            0x3_0000_0000,
            1024,
        )
        .unwrap();
        let imp1 = ipc_import(&mut table, exp.token).unwrap();
        let imp2 = ipc_import(&mut table, exp.token).unwrap();
        assert_eq!(table[0].ref_count, 2);

        // Owner frees while 2 importers remain -> defer VRAM free
        let (rc_own, act_own) = ipc_owner_free(&mut table, exp.slot_1based);
        assert_eq!(rc_own, GCL_IPC_OK);
        assert_eq!(act_own.should_free_vram, 0);
        assert_eq!(table[0].used, 1);
        assert_eq!(table[0].owner_freed, 1);
        assert_eq!(table[0].ref_count, 2);

        // First importer closes -> 1 importer still alive, still deferred
        let (rc_c1, act_c1) = ipc_close(&mut table, imp1.slot_1based);
        assert_eq!(rc_c1, GCL_IPC_OK);
        assert_eq!(act_c1.should_free_vram, 0);
        assert_eq!(table[0].used, 1);
        assert_eq!(table[0].ref_count, 1);

        // Last importer closes -> triggers deferred VRAM free & zeroes slot
        let (rc_c2, act_c2) = ipc_close(&mut table, imp2.slot_1based);
        assert_eq!(rc_c2, GCL_IPC_OK);
        assert_eq!(act_c2.should_free_vram, 1);
        assert_eq!(act_c2.va, 0x81_0000_0000);
        assert_eq!(act_c2.vram_pa, 0x3_0000_0000);
        assert_eq!(act_c2.vram_pages, 1024);
        assert_eq!(table[0], IpcEntry::default());
    }

    #[test]
    fn table_full_and_slot_reuse_after_free() {
        let mut table = [IpcEntry::default(); 2];
        let mut next_tok = 0u64;

        let e1 = ipc_export(&mut table, &mut next_tok, 0, 0x1000, 0x1000, 0x2000, 1).unwrap();
        let e2 = ipc_export(&mut table, &mut next_tok, 0, 0x3000, 0x1000, 0x4000, 1).unwrap();
        assert_eq!(e1.slot_1based, 1);
        assert_eq!(e2.slot_1based, 2);

        // Third export fails with FULL
        assert_eq!(
            ipc_export(&mut table, &mut next_tok, 0, 0x5000, 0x1000, 0x6000, 1),
            Err(GCL_IPC_ERR_FULL)
        );
        assert_eq!(next_tok, 2);

        // Free slot 1, then export succeeds in slot 1 with new token
        let (rc, act) = ipc_owner_free(&mut table, e1.slot_1based);
        assert_eq!(rc, GCL_IPC_OK);
        assert_eq!(act.should_free_vram, 1);

        let e3 = ipc_export(&mut table, &mut next_tok, 0, 0x5000, 0x1000, 0x6000, 1).unwrap();
        assert_eq!(e3.slot_1based, 1);
        assert_eq!(e3.token, GCL_IPC_MAGIC_HI | 3);
    }

    #[test]
    fn invalid_tokens_and_slots() {
        let mut table = [IpcEntry::default(); 2];
        let mut next_tok = 0u64;

        assert_eq!(
            ipc_export(&mut table, &mut next_tok, 0, 0, 0x1000, 0x2000, 1),
            Err(GCL_IPC_ERR_INVALID)
        );
        assert_eq!(
            ipc_export(&mut table, &mut next_tok, 0, 0x1000, 0x1000, 0x2000, 0),
            Err(GCL_IPC_ERR_INVALID)
        );
        assert_eq!(ipc_import(&mut table, 0), Err(GCL_IPC_ERR_INVALID));
        assert_eq!(
            ipc_import(&mut table, GCL_IPC_MAGIC_HI | 99),
            Err(GCL_IPC_ERR_NOT_FOUND)
        );

        let (rc, act) = ipc_close(&mut table, 0);
        assert_eq!(rc, GCL_IPC_ERR_INVALID);
        assert_eq!(act.should_free_vram, 0);

        let (rc, act) = ipc_close(&mut table, 3);
        assert_eq!(rc, GCL_IPC_ERR_INVALID);
        assert_eq!(act.should_free_vram, 0);

        let (rc, act) = ipc_close(&mut table, 1);
        assert_eq!(rc, GCL_IPC_ERR_NOT_FOUND);
        assert_eq!(act.should_free_vram, 0);

        let (rc, act) = ipc_owner_free(&mut table, 1);
        assert_eq!(rc, GCL_IPC_ERR_NOT_FOUND);
        assert_eq!(act.should_free_vram, 1);
    }

    #[test]
    fn ffi_null_and_roundtrip_safety() {
        let mut table = [IpcEntry::default(); 4];
        let mut next_tok = 0u64;
        let mut info = IpcSlotInfo::default();
        let mut act = IpcFreeAction::default();

        unsafe {
            assert_eq!(
                gcl_rs_ipc_export(
                    core::ptr::null_mut(),
                    4,
                    &mut next_tok,
                    0,
                    0x1000,
                    0x1000,
                    0x2000,
                    1,
                    &mut info
                ),
                GCL_IPC_ERR_INVALID
            );
            assert_eq!(
                gcl_rs_ipc_export(
                    table.as_mut_ptr(),
                    0,
                    &mut next_tok,
                    0,
                    0x1000,
                    0x1000,
                    0x2000,
                    1,
                    &mut info
                ),
                GCL_IPC_ERR_INVALID
            );
            assert_eq!(
                gcl_rs_ipc_import(core::ptr::null_mut(), 4, GCL_IPC_MAGIC_HI | 1, &mut info),
                GCL_IPC_ERR_INVALID
            );
            assert_eq!(
                gcl_rs_ipc_close(core::ptr::null_mut(), 4, 1, &mut act),
                GCL_IPC_ERR_INVALID
            );
            assert_eq!(act.should_free_vram, 0);
            assert_eq!(
                gcl_rs_ipc_owner_free(core::ptr::null_mut(), 4, 1, &mut act),
                GCL_IPC_ERR_INVALID
            );
            assert_eq!(act.should_free_vram, 1);

            // Valid FFI roundtrip
            assert_eq!(
                gcl_rs_ipc_export(
                    table.as_mut_ptr(),
                    4,
                    &mut next_tok,
                    0,
                    0x80_8000_0000,
                    0x10_0000,
                    0x5_0000_0000,
                    256,
                    &mut info
                ),
                GCL_IPC_OK
            );
            let mut imp_info = IpcSlotInfo::default();
            assert_eq!(
                gcl_rs_ipc_import(table.as_mut_ptr(), 4, info.token, &mut imp_info),
                GCL_IPC_OK
            );
            assert_eq!(imp_info, info);

            assert_eq!(
                gcl_rs_ipc_owner_free(table.as_mut_ptr(), 4, info.slot_1based, &mut act),
                GCL_IPC_OK
            );
            assert_eq!(act.should_free_vram, 0);

            assert_eq!(
                gcl_rs_ipc_close(table.as_mut_ptr(), 4, imp_info.slot_1based, &mut act),
                GCL_IPC_OK
            );
            assert_eq!(act.should_free_vram, 1);
            assert_eq!(act.va, 0x80_8000_0000);
            assert_eq!(act.vram_pa, 0x5_0000_0000);
            assert_eq!(act.vram_pages, 256);
        }
    }
}
