// SPDX-License-Identifier: GPL-2.0-only
//! GA10x read-only firmware preflight, pinned to Nouveau R535.113.01.
//! A structural match is neither authentication nor permission to boot.
//! See docs/ga10x.md for the exact Linux and linux-firmware revisions.

#[path = "ga10x_boot.rs"]
mod boot;
#[path = "ga10x_start.rs"]
mod start;
pub use start::{Board, Snapshot, gcl_ga10x_blockers};

// Decode the reference manifest at compile time. The Linux bridge and
// userspace inspection tool consume the same bytes and ordering.
const fn digest(hex: &[u8; 64]) -> [u8; 32] {
    const fn nibble(c: u8) -> u8 {
        match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            _ => panic!("invalid reference digest"),
        }
    }
    let mut result = [0; 32];
    let mut i = 0;
    while i < 32 {
        result[i] = nibble(hex[2 * i]) << 4 | nibble(hex[2 * i + 1]);
        i += 1;
    }
    result
}

#[unsafe(no_mangle)]
pub static gcl_ga10x_sha256: [[u8; 32]; 4] = [
    digest(b"e30231ec0d317021770e16c81ae2c0553f728d0344248827582f78132c9447d4"),
    digest(b"3ab46bf4c70d72e8fc89d98e6bdc9b83a61954a586629d26b8b5653a620237e0"),
    digest(b"09240c83595856a0fe70d2ab3ec7325455cd8adfc48ec7b47f6fced1e5431beb"),
    digest(b"076d2a0675131ad8a8de215c611ce4271289adcc03e2cf39995f9b29079e2136"),
];

const MISSING: u32 = 1;
const UNSUPPORTED: u32 = 2;
const BAD_SIZE: u32 = 3;
const BAD_HEADER: u32 = 4;
const BAD_LAYOUT: u32 = 5;

// Intersection of NVIDIA's 535.113.01 supported IDs and a named GA10x
// chip in pci.ids. Deliberately exclude unknown holes and engineering IDs.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_ga10x_chip(vendor: u16, device: u16, class: u32) -> u32 {
    if vendor != 0x10de || !matches!(class, 0x030000 | 0x030200) {
        return 0;
    }
    match device {
        0x2203
        | 0x2204
        | 0x2206..=0x2208
        | 0x220a
        | 0x220d
        | 0x2216
        | 0x2230..=0x2233
        | 0x2235..=0x2238 => 102,
        0x2414 | 0x2420 | 0x2438 | 0x2460 => 103,
        0x2482
        | 0x2484
        | 0x2486..=0x248a
        | 0x249c
        | 0x249d
        | 0x24a0
        | 0x24b0
        | 0x24b1
        | 0x24b6..=0x24bb
        | 0x24c7
        | 0x24c9
        | 0x24dc
        | 0x24dd
        | 0x24e0
        | 0x24fa => 104,
        0x2503 | 0x2504 | 0x2507 | 0x2508 | 0x2520 | 0x2521 | 0x2523 | 0x2531 | 0x2544 | 0x2560
        | 0x2563 | 0x2571 => 106,
        0x2582
        | 0x25a0
        | 0x25a2
        | 0x25a5..=0x25a7
        | 0x25a9..=0x25ad
        | 0x25b6
        | 0x25b8..=0x25bd
        | 0x25e0
        | 0x25e2
        | 0x25e5
        | 0x25ec
        | 0x25ed
        | 0x25f9..=0x25fb => 107,
        _ => 0,
    }
}

/// Nouveau nvkm/engine/device/base.c (Linux v6.14): PMC_BOOT_0[28:20].
/// Never derive an MMIO offset from PCI IDs or user input. A zero return
/// rejects both unsupported silicon and a disagreement with PCI discovery.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_ga10x_boot_chip(pci_chip: u32, boot0: u32) -> u32 {
    let chip = match (boot0 >> 20) & 0x1ff {
        0x172 => 102,
        0x173 => 103,
        0x174 => 104,
        0x176 => 106,
        0x177 => 107,
        _ => return 0,
    };
    if pci_chip == chip { chip } else { 0 }
}

const RM_BYTES: usize = 38_061_600;
const LOAD_BYTES: usize = 59_768;
const UNLOAD_BYTES: usize = 39_544;
const BL_BYTES: usize = 20_588;
pub const IMAGE_BYTES: [usize; 4] = [RM_BYTES, LOAD_BYTES, UNLOAD_BYTES, BL_BYTES];

// No packed references, unchecked offset arithmetic or indexing. These
// helpers also work when the firmware starts at an odd address.
fn le32(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*data.get(offset..)?.first_chunk()?))
}

fn le64(data: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_le_bytes(*data.get(offset..)?.first_chunk()?))
}

fn span(data: &[u8], start: u64, bytes: u64) -> Option<&[u8]> {
    if bytes == 0 {
        return None;
    }
    let end = start.checked_add(bytes)?;
    data.get(usize::try_from(start).ok()?..usize::try_from(end).ok()?)
}

fn rm_header(data: &[u8]) -> bool {
    // ELF64 little-endian ET_REL, EM_RISCV. No program headers, ten
    // ordinary section headers and string table index nine in this release.
    data.starts_with(b"\x7fELF\x02\x01\x01")
        && le32(data, 16) == Some(0x00f3_0001)
        && le32(data, 20) == Some(1)
        && le64(data, 24) == Some(0)
        && le64(data, 32) == Some(0)
        && le32(data, 52) == Some(64)
        && le32(data, 56) == Some(64 << 16)
        && le32(data, 60) == Some((9 << 16) | 10)
}

fn rm_layout(data: &[u8]) -> Option<(usize, usize)> {
    let off = le64(data, 40)?;
    if off.checked_add(640)? != data.len() as u64 {
        return None;
    }
    let sections = span(data, off, 640)?;
    let names_header = sections.get(9 * 64..)?;
    if le32(names_header, 4)? != 3 {
        return None;
    }
    let names = span(data, le64(names_header, 24)?, le64(names_header, 32)?)?;
    if names.len() != 126 || names.first() != Some(&0) || names.last() != Some(&0) {
        return None;
    }
    let mut prev = 64;
    let mut found = 0u8;
    let mut image_offset = 0;
    let mut signature_offset = 0;
    for (i, sh) in sections.as_chunks::<64>().0.iter().enumerate() {
        if i == 0 {
            if sh.iter().any(|&x| x != 0) {
                return None;
            }
            continue;
        }
        let start = le64(sh, 24)?;
        let size = le64(sh, 32)?;
        let end = start.checked_add(size)?;
        if start < prev || end > off || size == 0 {
            return None;
        }
        prev = end;
        let tail = names.get(le32(sh, 0)? as usize..)?;
        let name = tail.get(..tail.iter().position(|&c| c == 0)?)?;
        if name.is_empty() {
            return None;
        }
        let bit = match name {
            b".fwimage" if size == boot::IMAGE_BYTES as u64 => {
                image_offset = usize::try_from(start).ok()?;
                1
            }
            b".fwversion" if span(data, start, size)? == b"535.113.01\0" => 2,
            b".fwsignature_ga10x" if size == 4096 => {
                signature_offset = usize::try_from(start).ok()?;
                4
            }
            b".fwimage" | b".fwversion" | b".fwsignature_ga10x" => return None,
            _ => continue,
        };
        if le32(sh, 4)? != 1 || found & bit != 0 {
            return None;
        }
        found |= bit;
    }
    (found == 7).then_some((image_offset, signature_offset))
}

fn bin_header(data: &[u8]) -> bool {
    // nvfw_bin_hdr.bin_size describes a padded allocation, not file length.
    le32(data, 0) == Some(0x10de)
        && le32(data, 4) == Some(1)
        && le32(data, 8) == Some((data.len() as u32 + 255) & !255)
        && le32(data, 12) == Some(24)
}

fn bin_layout(data: &[u8], kind: u32) -> Option<()> {
    let start = u64::from(le32(data, 16)?);
    let size = u64::from(le32(data, 20)?);
    if start + size != data.len() as u64 {
        return None;
    }
    let desc = data.get(24..)?;
    if kind == 3 {
        // RM_RISCV_UCODE_DESC v5, 84 bytes. The 535.113.01 bootloader
        // stores manifest, monitor data and code at offsets in the payload.
        if start != 108
            || le32(desc, 0)? != 5
            || le32(desc, 56)? != 1
            || le32(desc, 76)? as u64 != size
        {
            return None;
        }
        let payload = span(data, start, size)?;
        for (field, expected_offset, expected_bytes) in [
            (32, 0, 2048),
            (40, 2048, 4096),
            (48, 6144, 9472),
            (4, 16384, 1112),
            (12, 17496, 16),
        ] {
            let offset = u64::from(le32(desc, field)?);
            let len = u64::from(le32(desc, field + 4)?);
            if (offset, len) != (expected_offset, expected_bytes) {
                return None;
            }
            span(payload, offset, len)?;
        }
        return Some(());
    }
    // Both booter images share this nvfw_hs_header_v2. Fix every absolute
    // offset before following it. The final field is a 36-byte load header.
    if start != 888
        || le32(desc, 0)? != 60
        || le32(desc, 4)? != 768
        || le32(desc, 8)? != 828
        || le32(desc, 12)? != 832
        || le32(desc, 16)? != 836
        || le32(desc, 20)? != 12
        || le32(desc, 24)? != 848
        || le32(desc, 28)? != 852
        || le32(desc, 32)? != 36
    {
        return None;
    }
    if le32(data, 832)? != 0
        || le32(data, 836)? != 1
        || le32(data, 840)? != 1
        || le32(data, 844)? != 3
        || le32(data, 848)? != 2
    {
        return None;
    }
    let load = span(data, 852, 36)?;
    let dmem = if kind == 1 { 33_792 } else { 18_944 };
    if le32(load, 0)? != 0
        || le32(load, 4)? != 256
        || le32(load, 8)? != dmem
        || u64::from(le32(load, 12)?) + u64::from(dmem) != size
        || le32(load, 16)? != 1
        || le32(load, 20)? != 256
        || le32(load, 24)? != dmem - 256
        || le32(data, 828)? != dmem + 16
    {
        return None;
    }
    Some(())
}

/// 0 = structural match, 1 = unavailable, 2 = unsupported chip/kind,
/// 3 = invalid length/pointer, 4 = bad container header, 5 = bad layout.
/// Kinds in Nouveau request order: GSP, booter load, booter unload, bootloader.
///
/// # Safety
/// A non-null pointer with the accepted size must refer to an immutable
/// readable firmware allocation of at least len bytes until this call returns.
/// It must be normal CPU memory, never an I/O aperture.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_ga10x_fw(chip: u32, kind: u32, data: *const u8, len: u64) -> u32 {
    if !matches!(chip, 102 | 103 | 104 | 106 | 107) {
        return UNSUPPORTED;
    }
    let Some(&size) = IMAGE_BYTES.get(kind as usize) else {
        return UNSUPPORTED;
    };
    if data.is_null() && len == 0 {
        return MISSING;
    }
    if data.is_null() || len != size as u64 || (data as usize).checked_add(size).is_none() {
        return BAD_SIZE;
    }
    // SAFETY: caller guarantees one live allocation. The accepted sizes
    // are all below 40 MiB and neither the length nor the address wraps.
    let buf = unsafe { core::slice::from_raw_parts(data, size) };
    let valid = if kind == 0 {
        if !rm_header(buf) {
            return BAD_HEADER;
        }
        rm_layout(buf).map(|_| ())
    } else {
        if !bin_header(buf) {
            return BAD_HEADER;
        }
        bin_layout(buf, kind)
    };
    if valid.is_some() { 0 } else { BAD_LAYOUT }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(kind: u32, data: &[u8]) -> u32 {
        // SAFETY: immutable borrow remains live through the call.
        unsafe { gcl_ga10x_fw(102, kind, data.as_ptr(), data.len() as u64) }
    }

    fn put(data: &mut [u8], start: usize, fields: &[u32]) {
        for (n, x) in fields.iter().enumerate() {
            let offset = start + 4 * n;
            data[offset..offset + 4].copy_from_slice(&x.to_le_bytes());
        }
    }

    #[test]
    fn boot_register_must_agree_with_the_pci_family() {
        for (code, chip) in [
            (0x172, 102),
            (0x173, 103),
            (0x174, 104),
            (0x176, 106),
            (0x177, 107),
        ] {
            let boot = (code << 20) | 0x00a1;
            assert_eq!(gcl_ga10x_boot_chip(chip, boot), chip);
            assert_eq!(gcl_ga10x_boot_chip(chip, boot | 0x8000_0000), chip);
            assert_eq!(gcl_ga10x_boot_chip(chip + 1, boot), 0);
            assert_eq!(gcl_ga10x_boot_chip(0, boot), 0);
        }
        for raw in [0, u32::MAX, 0x1750_00a1, 0x0720_00a1] {
            assert_eq!(gcl_ga10x_boot_chip(102, raw), 0);
        }
    }

    #[test]
    fn pci_identity_is_not_a_prefix_or_audio_match() {
        let chip = |device| gcl_ga10x_chip(0x10de, device, 0x030000);
        for (id, family) in [
            (0x2204, 102),
            (0x2414, 103),
            (0x2484, 104),
            (0x2503, 106),
            (0x2582, 107),
        ] {
            assert_eq!(chip(id), family);
            assert_eq!(gcl_ga10x_chip(0x10de, id, 0x030200), family);
            assert_eq!(gcl_ga10x_chip(0x1002, id, 0x030000), 0);
            assert_eq!(gcl_ga10x_chip(0x10de, id, 0x040300), 0);
        }
        for id in [
            0, 0x1aef, 0x20b0, 0x2205, 0x2234, 0x228b, 0x24bf, 0x25af, 0x2684, 0xffff,
        ] {
            assert_eq!(chip(id), 0);
        }
        assert_eq!((0..=u16::MAX).filter(|&d| chip(d) != 0).count(), 82);
    }

    #[test]
    fn absent_empty_and_oversized_inputs_are_distinct() {
        let null = core::ptr::null();
        // SAFETY: no firmware is supplied. Null must never be dereferenced.
        unsafe {
            assert_eq!(gcl_ga10x_fw(102, 0, null, 0), MISSING);
            assert_eq!(gcl_ga10x_fw(102, 0, null, RM_BYTES as u64), BAD_SIZE);
            assert_eq!(gcl_ga10x_fw(102, 0, null, u64::MAX), BAD_SIZE);
            assert_eq!(gcl_ga10x_fw(100, 0, null, 0), UNSUPPORTED);
            assert_eq!(gcl_ga10x_fw(102, 4, null, 0), UNSUPPORTED);
        }
        assert_eq!(check(1, &[]), BAD_SIZE);
        assert_eq!(check(2, &[0; 24]), BAD_SIZE);
        assert!(span(&[0; 4], u64::MAX, 2).is_none());
        assert!(span(&[0; 4], 0, 0).is_none());
    }

    #[test]
    fn booter_extent_and_descriptor_are_role_specific() {
        for (kind, size, dmem) in [(1, LOAD_BYTES, 33792u32), (2, UNLOAD_BYTES, 18944)] {
            let mut buf = vec![0; size + 1];
            let data = &mut buf[1..];
            let payload = (size - 888) as u32;
            put(
                data,
                0,
                &[
                    0x10de,
                    1,
                    (size as u32).next_multiple_of(256),
                    24,
                    888,
                    payload,
                ],
            );
            put(data, 24, &[60, 768, 828, 832, 836, 12, 848, 852, 36]);
            put(
                data,
                828,
                &[
                    dmem + 16,
                    0,
                    1,
                    1,
                    3,
                    2,
                    0,
                    256,
                    dmem,
                    payload - dmem,
                    1,
                    256,
                    dmem - 256,
                ],
            );
            assert_eq!(check(kind, data), 0);
            assert_eq!(check(3 - kind, data), BAD_SIZE);
            assert_eq!(check(kind, &data[..size - 1]), BAD_SIZE);
            for index in [
                0, 4, 8, 12, 16, 20, 24, 32, 40, 48, 52, 828, 844, 848, 860, 868, 876,
            ] {
                data[index] ^= 1;
                assert_eq!(
                    check(kind, data),
                    if index < 16 { BAD_HEADER } else { BAD_LAYOUT }
                );
                data[index] ^= 1;
            }
        }
    }

    #[test]
    fn monitor_offsets_are_pinned_even_inside_the_payload() {
        let mut d = vec![0; BL_BYTES];
        put(&mut d, 0, &[0x10de, 1, 20736, 24, 108, 20480]);
        put(
            &mut d,
            24,
            &[
                5, 16384, 1112, 17496, 16, 0, 0, 0, 0, 2048, 2048, 4096, 6144, 9472, 1, 0, 0, 0, 0,
                20480, 0,
            ],
        );
        assert_eq!(check(3, &d), 0);
        for off in [24, 28, 56, 64, 72, 76, 80, 100] {
            d[off] ^= 1;
            assert_eq!(check(3, &d), BAD_LAYOUT);
            d[off] ^= 1;
        }
    }

    #[test]
    fn elf_names_offsets_version_and_signature_are_bounded() {
        // Only container metadata is populated. No executable or signing
        // material is required to demonstrate a structural preflight.
        let mut d = vec![0; RM_BYTES];
        let sh = RM_BYTES - 640;
        let strings = sh - 126;
        d[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
        put(&mut d, 16, &[0x00f30001, 1]);
        put(&mut d, 40, &[sh as u32, 0, 0, 64, 64 << 16, (9 << 16) | 10]);
        let names = b"\0.fwimage\0.fwversion\0.fwsignature_ga10x\0.other\0";
        d[strings..strings + names.len()].copy_from_slice(names);
        let version = 64 + 38_043_648;
        d[version..version + 11].copy_from_slice(b"535.113.01\0");
        let mut section = |idx: usize, name, ty, start: usize, bytes| {
            put(&mut d, sh + 64 * idx, &[name, ty]);
            put(&mut d, sh + 64 * idx + 24, &[start as u32, 0, bytes]);
        };
        section(1, 1, 1, 64, 38_043_648);
        section(2, 10, 1, version, 11);
        section(3, 21, 1, version + 11, 4096);
        for i in 4..9 {
            section(i, 40, 1, version + 4110 + i, 1);
        }
        section(9, 40, 3, strings, 126);
        assert_eq!(check(0, &d), 0);
        for off in [
            4,
            5,
            18,
            40,
            47,
            60,
            62,
            version,
            strings + 23,
            sh + 64 + 31,
            sh + 128 + 24,
            sh + 192 + 32,
            sh + 576 + 24,
        ] {
            d[off] ^= 1;
            assert_ne!(check(0, &d), 0, "offset {off}");
            d[off] ^= 1;
        }
    }

    #[test]
    #[ignore = "requires four uncompressed linux-firmware files in GCL_GA10X_FW_DIR"]
    fn linux_firmware() {
        let dir = std::path::PathBuf::from(
            std::env::var_os("GCL_GA10X_FW_DIR").expect("GCL_GA10X_FW_DIR"),
        );
        for (kind, name) in ["gsp", "booter_load", "booter_unload", "bootloader"]
            .into_iter()
            .enumerate()
        {
            let data = std::fs::read(dir.join(format!("{name}-535.113.01.bin"))).unwrap();
            for chip in [102, 103, 104, 106, 107] {
                // SAFETY: the owned host buffer is live and immutable.
                assert_eq!(
                    unsafe { gcl_ga10x_fw(chip, kind as u32, data.as_ptr(), data.len() as u64) },
                    0
                );
            }
            if kind == 0 {
                boot::verify_fixture(&data);
            }
            assert_eq!(check(kind as u32, &data[..data.len() - 1]), BAD_SIZE);
        }
    }
}
