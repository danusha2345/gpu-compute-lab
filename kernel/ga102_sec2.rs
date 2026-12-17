// SPDX-License-Identifier: GPL-2.0-only
//! Read-only layout check for GA102 SEC2 booter_load and booter_unload
//! R535.113.01. See nvfw/hs.h and nvkm/subdev/gsp/ga102.c. The bridge
//! separately pins the entire file. This parser never chooses a signature,
//! modifies firmware, accesses fuses or claims hardware authentication.

use crate::ga10x::{IMAGE_BYTES, gcl_ga10x_fw};

const INVALID: i32 = -22;
const BAD_MSG: i32 = -74;
const SLOT: usize = 384;
type Report = [u32; 4];

fn word(data: &[u8], offset: usize) -> Option<usize> {
    Some(u32::from_le_bytes(*data.get(offset..)?.first_chunk()?) as usize)
}

fn span(data: &[u8], offset: usize, len: usize) -> Option<&[u8]> {
    data.get(offset..)?.get(..len)
}

// The common GA10x validator pins the role, offsets and metadata. Resolve
// nested ranges against the right parent: HS pointers are file-relative,
// load regions and patch_loc are relative to the payload, not the file.
fn describe(kind: u32, file: &[u8]) -> Option<Report> {
    // SAFETY: immutable slice of the exact checked file length.
    if unsafe { gcl_ga10x_fw(102, kind, file.as_ptr(), file.len() as u64) } != 0 {
        return None;
    }
    let hs = span(file, word(file, 12)?, 36)?;
    let payload = span(file, word(file, 16)?, word(file, 20)?)?;
    let load = span(file, word(hs, 28)?, word(hs, 32)?)?;
    let imem_start = word(load, 20)?;
    let imem = word(load, 24)?;
    let dmem_start = word(load, 8)?;
    let dmem = word(load, 12)?;
    // One application. Its data section is empty in both pinned images.
    if word(load, 28)? != imem_start
        || word(load, 32)? != 0
        || (imem_start | imem | dmem_start | dmem) & 255 != 0
        || imem == 0
        || imem_start.checked_add(imem)? != dmem_start
        || dmem_start.checked_add(dmem)? != payload.len()
    {
        return None;
    }
    let data = span(payload, dmem_start, dmem)?;
    let patch = word(file, word(hs, 8)?)?.checked_sub(dmem_start)?;
    let slot = span(data, patch, SLOT)?;
    let table = span(file, word(hs, 0)?, word(hs, 4)?)?;
    let count = word(file, word(hs, 24)?)?;
    let start = word(file, word(hs, 12)?)?;
    let sigs = span(table, start, count.checked_mul(SLOT)?)?;
    let (first, second) = sigs.split_first_chunk::<SLOT>()?;
    // Two slots are advertised. Only the first contains signature data.
    // Preserve this distinction and reject a pre-populated destination.
    if count != 2
        || second.len() != SLOT
        || first.iter().all(|&b| b == 0)
        || second.iter().any(|&b| b != 0)
        || slot.iter().any(|&b| b != 0)
    {
        return None;
    }
    Some([imem as u32, dmem as u32, count as u32, SLOT as u32])
}

/// kind 1 = load, 2 = unload. On success write IMEM bytes, DMEM bytes,
/// signature slot count and bytes per slot, in native u32s. On failure
/// leave output untouched. The slot count is not a valid signature count.
///
/// # Safety
/// For valid arguments the caller owns a readable, immutable firmware
/// allocation of len bytes and a separate writable buffer of four u32s.
/// Both allocations are ordinary CPU memory for the duration of this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_ga102_sec2(
    kind: u32,
    bytes: *const u8,
    len: usize,
    out: *mut u32,
) -> i32 {
    if !matches!(kind, 1 | 2)
        || bytes.is_null()
        || out.is_null()
        || !out.is_aligned()
        || IMAGE_BYTES.get(kind as usize) != Some(&len)
    {
        return INVALID;
    }
    let (Some(end), Some(limit)) = (
        bytes.addr().checked_add(len),
        out.addr().checked_add(size_of::<Report>()),
    ) else {
        return INVALID;
    };
    if bytes.addr() < limit && out.addr() < end {
        return INVALID;
    }
    // SAFETY: validated size, nonwrapping ranges and caller's guarantees.
    let file = unsafe { core::slice::from_raw_parts(bytes, len) };
    let Some(report) = describe(kind, file) else {
        return BAD_MSG;
    };
    // SAFETY: aligned, disjoint storage for exactly four u32s.
    unsafe { out.cast::<Report>().write(report) };
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(kind: u32, file: &[u8]) -> Result<Report, i32> {
        let mut out = [u32::MAX; 6];
        let rc = unsafe { gcl_ga102_sec2(kind, file.as_ptr(), file.len(), out[1..].as_mut_ptr()) };
        if rc != 0 {
            assert_eq!(out, [u32::MAX; 6]);
            return Err(rc);
        }
        assert_eq!((out[0], out[5]), (u32::MAX, u32::MAX));
        Ok(out[1..5].try_into().unwrap())
    }

    #[test]
    fn invalid_arguments_leave_storage_untouched() {
        let mut file = vec![0u8; IMAGE_BYTES[1]];
        let ptr = file.as_mut_ptr();
        let len = file.len();
        let mut dst = [0u32; 5];
        let out = dst.as_mut_ptr();
        unsafe {
            for args in [
                (3, ptr, len, out),
                (1, core::ptr::null_mut(), len, out),
                (1, ptr, len, core::ptr::null_mut()),
                (1, ptr, usize::MAX, out),
                (1, ptr, len, out.byte_add(1)),
                (1, ptr, len, ptr.cast()),
            ] {
                assert_eq!(gcl_ga102_sec2(args.0, args.1, args.2, args.3), INVALID);
            }
        }
        assert_eq!(dst, [0; 5]);
        assert_eq!(check(1, &file), Err(BAD_MSG));
    }

    #[test]
    fn reject_invalid_load_ranges_and_slot_layouts() {
        for (kind, start, size, report) in [
            (1, 33792u32, 25088u32, [33536, 25088, 2, 384]),
            (2, 18944, 19712, [18688, 19712, 2, 384]),
        ] {
            let len = IMAGE_BYTES[kind as usize];
            let mut storage = vec![0u8; len + 1];
            let file = &mut storage[1..];
            let mut put = |at, fields: &[u32]| {
                for (i, value) in fields.iter().enumerate() {
                    file[at + i * 4..at + i * 4 + 4].copy_from_slice(&value.to_le_bytes());
                }
            };
            put(
                0,
                &[
                    0x10de,
                    1,
                    len.next_multiple_of(256) as u32,
                    24,
                    888,
                    start + size,
                ],
            );
            put(24, &[60, 768, 828, 832, 836, 12, 848, 852, 36]);
            put(828, &[start + 16, 0, 1, 1, 3, 2]);
            put(852, &[0, 256, start, size, 1, 256, start - 256, 256, 0]);
            file[60] = 1;
            assert_eq!(check(kind, file), Ok(report));
            for off in [
                16,
                28,
                60,
                444,
                827,
                828,
                832,
                844,
                848,
                860,
                864,
                872,
                876,
                880,
                884,
                888 + start as usize + 16,
                888 + start as usize + 16 + SLOT - 1,
            ] {
                file[off] ^= 1;
                assert_eq!(check(kind, file), Err(BAD_MSG), "field {off}");
                file[off] ^= 1;
            }
        }
    }

    #[test]
    #[ignore = "requires uncompressed R535 SEC2 files in GCL_GA10X_FW_DIR"]
    fn pinned_sec2_files_and_cross_role_rejection() {
        let dir = std::path::PathBuf::from(std::env::var_os("GCL_GA10X_FW_DIR").unwrap());
        for (kind, name, want) in [
            (1, "booter_load-535.113.01.bin", [33536, 25088, 2, 384]),
            (2, "booter_unload-535.113.01.bin", [18688, 19712, 2, 384]),
        ] {
            let file = std::fs::read(dir.join(name)).unwrap();
            assert_eq!(check(kind, &file), Ok(want));
            assert_eq!(check(3 - kind, &file), Err(INVALID));
            assert_eq!(check(kind, &file[1..]), Err(INVALID));
        }
    }
}
