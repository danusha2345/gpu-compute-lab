// SPDX-License-Identifier: GPL-2.0-only
//! GA102 SEC2 booter_load and booter_unload, R535.113.01. See nvfw/hs.h
//! and nvkm/subdev/gsp/ga102.c. The bridge pins each entire input file.
//! The CPU assembles a private copy for subsequent hardware authentication.
//! No firmware file writes, MMIO, DMA publication or execution here.

use crate::ga10x::{IMAGE_BYTES, gcl_ga10x_fw};

const INVALID: i32 = -22;
const BAD_MSG: i32 = -74;
const IO: i32 = -5;
const KEY_REJECTED: i32 = -129;
const MISMATCH: i32 = -84;
const PAYLOAD_START: usize = 888;
const SLOT: usize = 384;
type Report = [u32; 4];
type Layout = [u32; 8];

struct Descriptor<'a> {
    report: Report,
    payload: &'a [u8],
    sigs: &'a [u8],
    imem_start: usize,
    dmem_start: usize,
    patch: usize,
    version: u32,
    engine: u32,
    ucode: u32,
}

fn word(data: &[u8], offset: usize) -> Option<usize> {
    Some(u32::from_le_bytes(*data.get(offset..)?.first_chunk()?) as usize)
}

fn span(data: &[u8], offset: usize, len: usize) -> Option<&[u8]> {
    data.get(offset..)?.get(..len)
}

// The common GA10x validator pins the role, offsets and metadata. Resolve
// nested ranges against the right parent: HS pointers are file-relative,
// load regions and patch_loc are relative to the payload, not the file.
fn describe(kind: u32, file: &[u8]) -> Option<Descriptor<'_>> {
    // SAFETY: immutable slice of the exact checked file length.
    if unsafe { gcl_ga10x_fw(102, kind, file.as_ptr(), file.len() as u64) } != 0 {
        return None;
    }
    let hs = span(file, word(file, 12)?, 36)?;
    let meta = span(file, word(hs, 16)?, word(hs, 20)?)?;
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
    Some(Descriptor {
        report: [imem as u32, dmem as u32, count as u32, SLOT as u32],
        payload,
        sigs,
        imem_start,
        dmem_start,
        patch,
        version: word(meta, 0)? as u32,
        engine: word(meta, 4)? as u32,
        ucode: word(meta, 8)? as u32,
    })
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
    let Some(desc) = describe(kind, file) else {
        return BAD_MSG;
    };
    // SAFETY: aligned, disjoint storage for exactly four u32s.
    unsafe { out.cast::<Report>().write(desc.report) };
    0
}

// nvkm/falcon/ga100.c::ga100_flcn_fw_signature. For the two pinned
// SEC2 images the production version is 1, engine is 1 and ucode is 3.
// NV_FUSE_OPT_FPF_SEC2_UCODE3_VERSION_DATA is bits 15:0 of BAR0
// 0x824140 + (3 - 1) * 4 = 0x824148. Reject reserved bits and bus errors.
// This is not the FWSEC signature mask algorithm used on the GSP Falcon.
fn slot_index(fuse: u32, version: u32, count: u32) -> Result<u32, i32> {
    if fuse > u16::MAX as u32 {
        return Err(IO);
    }
    let index = if fuse == 0 {
        count.checked_sub(1)
    } else {
        version.checked_sub(u32::BITS - fuse.leading_zeros())
    };
    index.filter(|&i| i < count).ok_or(KEY_REJECTED)
}

struct Plan<'a> {
    layout: Layout,
    prefix: &'a [u8],
    signature: &'a [u8; SLOT],
    suffix: &'a [u8],
}

impl<'a> Descriptor<'a> {
    fn select(self, fuse: u32) -> Result<Plan<'a>, i32> {
        let [imem, dmem, count, _] = self.report;
        if (self.engine, self.ucode) != (1, 3) {
            return Err(BAD_MSG);
        }
        let index = slot_index(fuse, self.version, count)?;
        let signature = self
            .sigs
            .as_chunks::<SLOT>()
            .0
            .get(index as usize)
            .ok_or(BAD_MSG)?;
        // A zero fuse selects the last slot. Both R535 files leave that
        // slot empty. Never substitute another slot for the requested one.
        if signature.iter().all(|&b| b == 0) {
            return Err(KEY_REJECTED);
        }
        let loc = self.dmem_start.checked_add(self.patch).ok_or(BAD_MSG)?;
        let (prefix, rest) = self.payload.split_at_checked(loc).ok_or(BAD_MSG)?;
        let (_, suffix) = rest.split_first_chunk::<SLOT>().ok_or(BAD_MSG)?;
        Ok(Plan {
            layout: [
                self.imem_start as u32,
                imem,
                self.dmem_start as u32,
                dmem,
                self.patch as u32,
                index,
                self.engine,
                self.ucode,
            ],
            prefix,
            signature,
            suffix,
        })
    }
}

// Check every interval before borrowing any part of the firmware. Equal
// input/output lengths do not establish that the allocations are distinct.
unsafe fn plan<'a>(
    kind: u32,
    bytes: *const u8,
    len: usize,
    fuse: u32,
    image: *const u8,
    image_len: usize,
    out: *const u32,
) -> Result<Plan<'a>, i32> {
    if !matches!(kind, 1 | 2)
        || IMAGE_BYTES.get(kind as usize) != Some(&len)
        || len.checked_sub(PAYLOAD_START) != Some(image_len)
        || bytes.is_null()
        || image.is_null()
        || out.is_null()
        || !out.is_aligned()
    {
        return Err(INVALID);
    }
    let a = bytes.addr();
    let b = image.addr();
    let c = out.addr();
    let end_a = a.checked_add(len).ok_or(INVALID)?;
    let end_b = b.checked_add(image_len).ok_or(INVALID)?;
    let end_c = c.checked_add(size_of::<Layout>()).ok_or(INVALID)?;
    if (a < end_b && b < end_a) || (a < end_c && c < end_a) || (b < end_c && c < end_b) {
        return Err(INVALID);
    }
    // SAFETY: caller keeps this input alive and immutable throughout 'a.
    let file = unsafe { core::slice::from_raw_parts(bytes, len) };
    let desc = describe(kind, file).ok_or(BAD_MSG)?;
    if desc.payload.len() != image_len {
        return Err(BAD_MSG);
    }
    desc.select(fuse)
}

// One memcpy per function keeps LLVM from caching its GOT address and
// emitting indirect calls, which the freestanding kernel build rejects.
#[inline(never)]
unsafe fn copy_part(dst: *mut u8, src: &[u8]) {
    // SAFETY: the caller checked the destination and its disjointness.
    unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), dst, src.len()) };
}

/// Assemble a private payload. The layout contains IMEM offset and size,
/// DMEM offset and size, signature offset within DMEM, selected slot, engine
/// ID and ucode ID. All offsets and sizes are in bytes. No writes on error.
///
/// # Safety
/// For valid arguments the caller holds the immutable digest-pinned file,
/// an exclusive image buffer of len - 888 bytes and eight writable u32s.
/// All are separate CPU allocations inaccessible to any DMA engine.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_ga102_sec2_prepare(
    kind: u32,
    bytes: *const u8,
    len: usize,
    fuse: u32,
    image: *mut u8,
    image_len: usize,
    out: *mut u32,
) -> i32 {
    // SAFETY: caller owns the buffers throughout this call.
    let p = match unsafe { plan(kind, bytes, len, fuse, image, image_len, out) } {
        Ok(p) => p,
        Err(e) => return e,
    };
    // SAFETY: plan proved disjoint ranges and partitioned the entire
    // payload at the exact DMEM destination specified by its HS header.
    unsafe {
        let dst = image.add(p.prefix.len());
        copy_part(image, p.prefix);
        copy_part(dst, p.signature);
        copy_part(dst.add(SLOT), p.suffix);
        out.cast::<Layout>().write(p.layout);
    }
    0
}

/// Re-derive the expected layout from the pinned source and the raw fuse.
/// Check the entire CPU-owned payload, including the unused OS prefix.
///
/// # Safety
/// As for gcl_ga102_sec2_prepare, with initialized, readable image and
/// layout buffers. All memory must remain immutable for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_ga102_sec2_verify(
    kind: u32,
    bytes: *const u8,
    len: usize,
    fuse: u32,
    image: *const u8,
    image_len: usize,
    out: *const u32,
) -> i32 {
    // SAFETY: caller holds all three inputs through verification.
    let p = match unsafe { plan(kind, bytes, len, fuse, image, image_len, out) } {
        Ok(p) => p,
        Err(e) => return e,
    };
    // SAFETY: plan checked sizes, alignment and address arithmetic.
    let actual = unsafe { core::slice::from_raw_parts(image, image_len) };
    let layout = unsafe { out.cast::<Layout>().read() };
    if layout != p.layout
        || !actual.starts_with(p.prefix)
        || !actual.ends_with(p.suffix)
        || span(actual, p.prefix.len(), SLOT) != Some(p.signature.as_slice())
    {
        return MISMATCH;
    }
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
    fn sec2_version_is_the_position_of_the_highest_set_bit() {
        assert_eq!(slot_index(0, 1, 2), Ok(1));
        assert_eq!(slot_index(1, 1, 2), Ok(0));
        for raw in 2..=0xffff {
            assert_eq!(slot_index(raw, 1, 2), Err(KEY_REJECTED));
        }
        assert_eq!(slot_index(4, 3, 4), Ok(0));
        assert_eq!(slot_index(0, 1, 0), Err(KEY_REJECTED));
        assert_eq!(slot_index(1, 9, 2), Err(KEY_REJECTED));
        for invalid in [0x10000, 0x10001, 0xbad0_0000, u32::MAX] {
            assert_eq!(slot_index(invalid, 1, 2), Err(IO));
        }
    }

    #[test]
    fn reject_invalid_private_buffers_before_any_write() {
        let len = IMAGE_BYTES[1];
        let mut file = vec![0u8; len];
        let mut buf = vec![0x5au8; len];
        let mut desc = [0x77u32; 9];
        let src = file.as_mut_ptr();
        let dst = buf.as_mut_ptr();
        let out = desc.as_mut_ptr();
        let n = len - PAYLOAD_START;
        unsafe {
            for (p, bytes, q) in [
                (dst, n - 1, out),
                (dst, n + 1, out),
                (dst, usize::MAX, out),
                (dst, n, out.byte_add(1)),
                (dst, n, core::ptr::null_mut()),
                (core::ptr::null_mut(), n, out),
                (src.add(64), n, out),
                (dst, n, src.cast()),
                (dst, n, dst.add(4).cast()),
            ] {
                assert_eq!(gcl_ga102_sec2_prepare(1, src, len, 1, p, bytes, q), INVALID);
                assert_eq!(gcl_ga102_sec2_verify(1, src, len, 1, p, bytes, q), INVALID);
            }
            assert_eq!(gcl_ga102_sec2_prepare(1, src, len, 1, dst, n, out), BAD_MSG);
        }
        assert_eq!(desc, [0x77; 9]);
        assert!(file.iter().all(|&b| b == 0));
        assert!(buf.iter().all(|&b| b == 0x5a));
    }

    fn exercise_private_copy(kind: u32, file: &[u8], report: Report) {
        let len = file.len();
        let n = len - 888;
        let mut guarded = vec![0xa5; n + 2];
        let mut layout = [u32::MAX; 10];
        let saved = file.to_vec();
        let call = |dst: &mut [u8], desc: &mut [u32], fuse| unsafe {
            gcl_ga102_sec2_prepare(
                kind,
                file.as_ptr(),
                len,
                fuse,
                dst.as_mut_ptr(),
                dst.len(),
                desc.as_mut_ptr(),
            )
        };
        let verify = |dst: &[u8], desc: &[u32], fuse| unsafe {
            gcl_ga102_sec2_verify(
                kind,
                file.as_ptr(),
                len,
                fuse,
                dst.as_ptr(),
                dst.len(),
                desc.as_ptr(),
            )
        };
        let dst = &mut guarded[1..=n];
        let desc = &mut layout[1..9];
        for (fuse, error) in [
            (0, KEY_REJECTED),
            (2, KEY_REJECTED),
            (0xffff, KEY_REJECTED),
            (0xbad0_0000, IO),
            (u32::MAX, IO),
        ] {
            assert_eq!(call(dst, desc, fuse), error);
            assert_eq!(verify(dst, desc, fuse), error);
            assert!(dst.iter().all(|&b| b == 0xa5));
            assert_eq!(desc, [u32::MAX; 8]);
        }
        let dmem = report[0] + 256;
        let patch = dmem as usize + 16;
        assert_eq!(call(dst, desc, 1), 0);
        assert_eq!(desc, [256, report[0], dmem, report[1], 16, 0, 1, 3]);
        let mut expected = file[888..].to_vec();
        expected[patch..patch + 384].copy_from_slice(&file[60..444]);
        assert_eq!(dst, expected);
        assert_eq!(verify(dst, desc, 1), 0);
        assert_eq!(verify(dst, desc, 0), KEY_REJECTED);
        for i in [
            0,
            255,
            256,
            dmem as usize - 1,
            patch - 1,
            patch,
            patch + 383,
            patch + 384,
            n - 1,
        ] {
            dst[i] ^= 0x80;
            assert_eq!(verify(dst, desc, 1), MISMATCH);
            dst[i] ^= 0x80;
        }
        for i in 0..8 {
            desc[i] ^= 1;
            assert_eq!(verify(dst, desc, 1), MISMATCH);
            desc[i] ^= 1;
        }
        assert_eq!(verify(dst, desc, 1), 0);
        assert_eq!((guarded[0], guarded[n + 1]), (0xa5, 0xa5));
        assert_eq!((layout[0], layout[9]), (u32::MAX, u32::MAX));
        assert_eq!(file, saved);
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
            exercise_private_copy(kind, file, report);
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
            exercise_private_copy(kind, &file, want);
            assert_eq!(check(3 - kind, &file), Err(INVALID));
            assert_eq!(check(kind, &file[1..]), Err(INVALID));
        }
    }
}
