// SPDX-License-Identifier: GPL-2.0-only
//! Panic-free `no_std` NVIDIA VBIOS container / PCI expansion ROM / BIT / FWSEC
//! descriptor parser, FRTS DMEM command patcher, and WPR2 firmware layout
//! calculator.
//!
//! Formats follow NVIDIA 610.43.03 (`kernel_gsp_fwsec.c`, `kernel_gsp_vbios_tu102.c`).
//! Shared between the Windows KMDF driver (`win/gcl_kmdf/gpu_unlock/vbios_610.c`
//! and `layout_610.c`, compiled via `kernel/policy.rs` into `gcl_policy.obj`)
//! and host `cargo test --test pci_policy`.

use core::slice;

pub const GCL_RS_VBIOS_OK: u32 = 0;
pub const GCL_RS_VBIOS_ERR_EINVAL: u32 = 1;
pub const GCL_RS_VBIOS_ERR_EOPNOTSUPP: u32 = 2;
pub const GCL_RS_VBIOS_ERR_ENOENT: u32 = 3;
pub const GCL_RS_VBIOS_ERR_ERANGE: u32 = 4;
pub const GCL_RS_VBIOS_ERR_EOVERFLOW: u32 = 5;

pub const GCL_RS_VBIOS_MAX_ROM_LEN: usize = 1024 * 1024;
pub const GCL_RS_VBIOS_DEFAULT_FWSEC_APP: u8 = 0x85;

const NVGI_MAGIC: u32 = 0x4947_564e; // "NVGI"
const RFRD_MAGIC: u32 = 0x4452_4652; // "RFRD"
const PCIR_MAGIC: u32 = 0x5249_4350; // "PCIR"
const NPDS_MAGIC: u32 = 0x5344_504e; // "NPDS"
const RGIS_MAGIC: u32 = 0x5349_4752; // "RGIS"
const NPDE_MAGIC: u32 = 0x4544_504e; // "NPDE"
const BIT_HEADER_ID: u16 = 0xb8ff;
const BIT_SIGNATURE: u32 = 0x0054_4942; // "BIT\0"

const MAX_EXPANSION_IMAGES: u32 = 8;
const PKC_SIG_BYTES: u32 = 384;
const FRTS_CMD_LEN: usize = 44;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsVbiosFwsec {
    pub version: u32,
    pub image_off: u32,
    pub image_size: u32,
    pub imem_pa: u32,
    pub imem_size: u32,
    pub imem_va: u32,
    pub imem_ns_size: u32,
    pub imem_sec_pa: u32,
    pub imem_sec_size: u32,
    pub dmem_pa: u32,
    pub data_off: u32,
    pub dmem_size: u32,
    pub pkc_off: u32,
    pub interface_off: u32,
    pub ucode_id: u32,
    pub engine_mask: u32,
    pub sig_count: u32,
    pub sig_versions: u32,
    pub sig_off: u32,
    pub sig_bytes: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsLayoutIn {
    pub usable_fb: u64,
    pub vga_base: u64,
    pub mmu_lock_valid: u32,
    pub _pad0: u32,
    pub mmu_lock_low: u64,
    pub frts_size: u64,
    pub boot_size: u64,
    pub image_size: u64,
    pub nonwpr_size: u64,
    pub heap_request: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsLayoutOut {
    pub reserved_top: u64,
    pub wpr_end: u64,
    pub frts_offset: u64,
    pub boot_offset: u64,
    pub gsp_offset: u64,
    pub heap_offset: u64,
    pub heap_size: u64,
    pub wpr_start: u64,
    pub nonwpr_start: u64,
}

#[inline]
fn range_ok(length: u64, off: u64, bytes: u64) -> bool {
    off <= length && bytes <= length - off
}

#[inline]
fn r8(buf: &[u8], off: u64) -> Option<u8> {
    let idx = usize::try_from(off).ok()?;
    buf.get(idx).copied()
}

#[inline]
fn r16(buf: &[u8], off: u64) -> Option<u16> {
    let idx = usize::try_from(off).ok()?;
    let end = idx.checked_add(2)?;
    let bytes = buf.get(idx..end)?;
    Some(u16::from_le_bytes([bytes[0], bytes[1]]))
}

#[inline]
fn r32(buf: &[u8], off: u64) -> Option<u32> {
    let idx = usize::try_from(off).ok()?;
    let end = idx.checked_add(4)?;
    let bytes = buf.get(idx..end)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

#[inline]
fn w32(buf: &mut [u8], off: usize, value: u32) -> bool {
    let Some(end) = off.checked_add(4) else {
        return false;
    };
    let Some(dst) = buf.get_mut(off..end) else {
        return false;
    };
    dst.copy_from_slice(&value.to_le_bytes());
    true
}

#[inline]
fn rom_signature(sig: u16) -> bool {
    matches!(sig, 0xaa55 | 0x4e56 | 0xbb77)
}

#[inline]
fn data_signature(sig: u32) -> bool {
    matches!(sig, PCIR_MAGIC | NPDS_MAGIC | RGIS_MAGIC)
}

/// Walk PCI expansion ROM chain (PCIR / NPDS / RGIS + optional NPDE) and
/// return the byte adjustment between the base x86 ROM image and the 0xE0
/// extension image.
pub fn parse_expansion(rom: &[u8]) -> Result<u32, u32> {
    let length = rom.len() as u64;
    let first_sig = r16(rom, 0).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
    if !rom_signature(first_sig) {
        return Err(GCL_RS_VBIOS_ERR_EINVAL);
    }

    let mut pos: u32 = 0;
    let mut base: u32 = 0;
    let mut ext: u32 = 0;
    let mut images: u32 = 0;

    loop {
        images += 1;
        if images > MAX_EXPANSION_IMAGES || !range_ok(length, pos as u64, 0x1a) {
            return Err(GCL_RS_VBIOS_ERR_EINVAL);
        }
        let img_sig = r16(rom, pos as u64).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
        if !rom_signature(img_sig) {
            return Err(GCL_RS_VBIOS_ERR_EINVAL);
        }

        let pcir_rel = r16(rom, (pos as u64) + 0x18).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? as u64;
        let pcir = (pos as u64)
            .checked_add(pcir_rel)
            .ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
        if !range_ok(length, pcir, 0x16) {
            return Err(GCL_RS_VBIOS_ERR_EINVAL);
        }

        let sig = r32(rom, pcir).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
        if !data_signature(sig) {
            return Err(GCL_RS_VBIOS_ERR_EINVAL);
        }

        let mut bytes = (r16(rom, pcir + 0x10).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? as u32) * 512;
        let mut last = r8(rom, pcir + 0x15).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? & 0x80;
        let pcir_len = r16(rom, pcir + 0x0a).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? as u64;
        let npde = pcir
            .checked_add(pcir_len)
            .and_then(|v| v.checked_add(15))
            .ok_or(GCL_RS_VBIOS_ERR_EINVAL)?
            & !15u64;

        if range_ok(length, npde, 4) && r32(rom, npde) == Some(NPDE_MAGIC) {
            if !range_ok(length, npde, 10) {
                return Err(GCL_RS_VBIOS_ERR_EINVAL);
            }
            let ext_rev = r16(rom, npde + 4).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
            let ext_len = r16(rom, npde + 6).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
            if ext_rev == 0x100 || ext_rev == 0x101 {
                let sub = (r16(rom, npde + 8).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? as u32) * 512;
                if ext_len < 10 || !range_ok(length, npde, ext_len as u64) {
                    return Err(GCL_RS_VBIOS_ERR_EINVAL);
                }
                if ext_len > 10 {
                    last = r8(rom, npde + 10).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? & 0x80;
                } else if sub < bytes {
                    last = 0;
                }
                bytes = sub;
            }
        }

        if bytes == 0 || !range_ok(length, pos as u64, bytes as u64) {
            return Err(GCL_RS_VBIOS_ERR_EINVAL);
        }

        let code_type = r8(rom, pcir + 0x14).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
        if base == 0 && code_type == 0 {
            base = bytes;
        }
        if ext == 0 && code_type == 0xe0 {
            ext = pos;
        }
        if last != 0 {
            break;
        }
        pos = pos.checked_add(bytes).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
    }

    if ext != 0 && base != 0 && ext < base {
        return Err(GCL_RS_VBIOS_ERR_EINVAL);
    }
    Ok(if ext != 0 && base != 0 {
        ext - base
    } else {
        0
    })
}

/// Parse an FWSEC v2 (generic-loader: TU102/GA100) or v3 (PKC-signed: GA10x/AD10x)
/// descriptor at `off` within `rom`.
fn parse_descriptor(rom: &[u8], off: u64) -> Result<GclRsVbiosFwsec, u32> {
    let length = rom.len() as u64;
    if !range_ok(length, off, 44) {
        return Err(GCL_RS_VBIOS_ERR_EINVAL);
    }

    let mut fw = GclRsVbiosFwsec::default();
    let hdr = r32(rom, off).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
    let size = hdr >> 16;
    fw.version = (hdr >> 8) & 0xff;

    /* v2 generic-loader descriptor (TU102 / GA100). */
    if (hdr & 1) != 0 && fw.version == 2 {
        if size < 60 || !range_ok(length, off, size as u64) {
            return Err(GCL_RS_VBIOS_ERR_EINVAL);
        }
        if r32(rom, off + 12) != Some(0) || r32(rom, off + 44) != Some(0) {
            return Err(GCL_RS_VBIOS_ERR_EINVAL);
        }
        let stored = r32(rom, off + 4).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
        if stored == 0 || stored > u32::MAX - 255 {
            return Err(GCL_RS_VBIOS_ERR_EINVAL);
        }
        fw.image_size = (stored + 255) & !255u32;
        let img_off = off
            .checked_add(size as u64)
            .ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
        if !range_ok(length, img_off, fw.image_size as u64) {
            return Err(GCL_RS_VBIOS_ERR_EINVAL);
        }
        fw.image_off = u32::try_from(img_off).map_err(|_| GCL_RS_VBIOS_ERR_EINVAL)?;
        fw.interface_off = r32(rom, off + 16).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
        fw.imem_pa = r32(rom, off + 20).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
        fw.imem_size = r32(rom, off + 24).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
        fw.imem_va = r32(rom, off + 28).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
        let sec_base = r32(rom, off + 32).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
        let sec_size = r32(rom, off + 36).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;

        if sec_size > fw.imem_size
            || sec_size > u32::MAX - 255
            || sec_base < fw.imem_va
            || (sec_base - fw.imem_va) > u32::MAX - fw.imem_pa
        {
            return Err(GCL_RS_VBIOS_ERR_EINVAL);
        }
        fw.imem_sec_size = (sec_size + 255) & !255u32;
        fw.imem_ns_size = fw.imem_size - sec_size;
        fw.imem_sec_pa = (sec_base - fw.imem_va) + fw.imem_pa;
        fw.data_off = r32(rom, off + 40).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
        fw.dmem_pa = r32(rom, off + 44).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
        fw.dmem_size = r32(rom, off + 48).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;

        let code_size_aligned = fw
            .imem_size
            .checked_add(255)
            .ok_or(GCL_RS_VBIOS_ERR_EINVAL)?
            & !255u32;
        let data_size_aligned = fw
            .dmem_size
            .checked_add(255)
            .ok_or(GCL_RS_VBIOS_ERR_EINVAL)?
            & !255u32;

        if fw.imem_size == 0
            || fw.dmem_size == 0
            || !range_ok(fw.image_size as u64, 0, fw.imem_size as u64)
            || !range_ok(
                fw.image_size as u64,
                fw.imem_sec_pa as u64,
                fw.imem_sec_size as u64,
            )
            || !range_ok(
                fw.image_size as u64,
                fw.data_off as u64,
                fw.dmem_size as u64,
            )
            || !range_ok(
                code_size_aligned as u64,
                fw.imem_pa as u64,
                fw.imem_size as u64,
            )
            || !range_ok(
                code_size_aligned as u64,
                fw.imem_sec_pa as u64,
                fw.imem_sec_size as u64,
            )
            || !range_ok(
                data_size_aligned as u64,
                fw.dmem_pa as u64,
                fw.dmem_size as u64,
            )
            || !range_ok(fw.dmem_size as u64, fw.interface_off as u64, 4)
        {
            return Err(GCL_RS_VBIOS_ERR_EINVAL);
        }
        return Ok(fw);
    }

    /* v3 descriptor: bit 0 set, version 3 in bits 15:8, size in bits 31:16. */
    if (hdr & 1) == 0 || fw.version != 3 || size < 44 {
        return Err(GCL_RS_VBIOS_ERR_EOPNOTSUPP);
    }
    if !range_ok(length, off, size as u64) {
        return Err(GCL_RS_VBIOS_ERR_EINVAL);
    }
    let stored = r32(rom, off + 4).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
    if stored == 0 || stored > u32::MAX - 255 {
        return Err(GCL_RS_VBIOS_ERR_EINVAL);
    }
    fw.image_size = (stored + 255) & !255u32;
    let img_off = off
        .checked_add(size as u64)
        .ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
    if !range_ok(length, img_off, fw.image_size as u64) {
        return Err(GCL_RS_VBIOS_ERR_EINVAL);
    }
    fw.image_off = u32::try_from(img_off).map_err(|_| GCL_RS_VBIOS_ERR_EINVAL)?;
    fw.pkc_off = r32(rom, off + 8).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
    fw.interface_off = r32(rom, off + 12).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
    fw.imem_pa = r32(rom, off + 16).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
    fw.imem_size = r32(rom, off + 20).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
    fw.imem_va = r32(rom, off + 24).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
    fw.dmem_pa = r32(rom, off + 28).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
    fw.dmem_size = r32(rom, off + 32).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
    fw.data_off = fw.imem_size;
    fw.engine_mask = r16(rom, off + 36).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? as u32;
    fw.ucode_id = r8(rom, off + 38).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? as u32;
    fw.sig_count = r8(rom, off + 39).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? as u32;
    fw.sig_versions = r16(rom, off + 40).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? as u32;
    fw.sig_off = u32::try_from(off + 44).map_err(|_| GCL_RS_VBIOS_ERR_EINVAL)?;
    fw.sig_bytes = size - 44;

    let count = fw.sig_versions.count_ones();
    let expected_sig_bytes = count
        .checked_mul(PKC_SIG_BYTES)
        .ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
    let dmem_aligned = ((fw.dmem_size as u64) + 255) & !255u64;

    if fw.ucode_id == 0
        || fw.ucode_id > 16
        || fw.engine_mask == 0
        || count == 0
        || count != fw.sig_count
        || fw.sig_bytes != expected_sig_bytes
        || fw.imem_size == 0
        || fw.dmem_size == 0
        || !range_ok(
            fw.image_size as u64,
            fw.data_off as u64,
            fw.dmem_size as u64,
        )
        || !range_ok(fw.image_size as u64, fw.data_off as u64, dmem_aligned)
        || !range_ok(
            fw.dmem_size as u64,
            fw.pkc_off as u64,
            PKC_SIG_BYTES as u64,
        )
        || !range_ok(fw.dmem_size as u64, fw.interface_off as u64, 4)
    {
        return Err(GCL_RS_VBIOS_ERR_EINVAL);
    }

    Ok(fw)
}

/// Parse an NVIDIA VBIOS PROM image (optionally wrapped in an NVGI v3 IFR
/// container) and extract the FWSEC descriptor for `app_id`.
pub fn parse_vbios_fwsec(rom_full: &[u8], app_id: u8) -> Result<GclRsVbiosFwsec, u32> {
    if rom_full.len() > GCL_RS_VBIOS_MAX_ROM_LEN {
        return Err(GCL_RS_VBIOS_ERR_EINVAL);
    }

    let mut image_base: u32 = 0;
    let rom: &[u8] = if rom_full.len() >= 12 && r32(rom_full, 0) == Some(NVGI_MAGIC) {
        let version = (r32(rom_full, 4).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? >> 8) & 0xff;
        if version != 3 {
            return Err(GCL_RS_VBIOS_ERR_EOPNOTSUPP);
        }
        let total = (r32(rom_full, 8).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? & 0xfffff) as u64;
        let flash = r32(rom_full, total).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
        let dir = (flash as u64)
            .checked_add(0x1000)
            .ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
        if !range_ok(rom_full.len() as u64, dir, 12) || r32(rom_full, dir) != Some(RFRD_MAGIC) {
            return Err(GCL_RS_VBIOS_ERR_EINVAL);
        }
        let image = r32(rom_full, dir + 8).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
        if image == 0
            || (image & 3) != 0
            || !range_ok(rom_full.len() as u64, image as u64, 2)
            || r16(rom_full, image as u64) != Some(0xaa55)
        {
            return Err(GCL_RS_VBIOS_ERR_EINVAL);
        }
        image_base = image;
        rom_full
            .get(image as usize..)
            .ok_or(GCL_RS_VBIOS_ERR_EINVAL)?
    } else {
        rom_full
    };

    let adjust = parse_expansion(rom)?;
    let length = rom.len() as u64;
    if rom.len() < 12 {
        return Err(GCL_RS_VBIOS_ERR_ENOENT);
    }

    let max_bit = rom.len() - 12;
    for bit in 0..=max_bit {
        let bit64 = bit as u64;
        if r16(rom, bit64) != Some(BIT_HEADER_ID) || r32(rom, bit64 + 2) != Some(BIT_SIGNATURE) {
            continue;
        }
        let size = r8(rom, bit64 + 8).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? as u64;
        let stride = r8(rom, bit64 + 9).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? as u64;
        let tokens = r8(rom, bit64 + 10).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? as u64;
        if size < 12 || stride < 6 || !range_ok(length, bit64, size) {
            return Err(GCL_RS_VBIOS_ERR_EINVAL);
        }

        let header_slice = rom
            .get(bit..bit + (size as usize))
            .ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
        let sum = header_slice
            .iter()
            .fold(0u8, |acc, &b| acc.wrapping_add(b));
        if sum != 0 {
            continue;
        }

        let tokens_off = bit64 + size;
        let tokens_bytes = tokens
            .checked_mul(stride)
            .ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
        if !range_ok(length, tokens_off, tokens_bytes) {
            return Err(GCL_RS_VBIOS_ERR_EINVAL);
        }

        for i in 0..tokens {
            let tok_off = tokens_off + i * stride;
            let tok_id = r8(rom, tok_off).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
            let tok_ver = r8(rom, tok_off + 1).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
            let tok_len = r16(rom, tok_off + 2).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? as u64;
            if tok_id != 0x70 || tok_ver != 2 || tok_len < 4 {
                continue;
            }
            let ptr = if stride >= 8 {
                r32(rom, tok_off + 4).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? as u64
            } else {
                r16(rom, tok_off + 4).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? as u64
            };
            if !range_ok(length, ptr, tok_len) {
                return Err(GCL_RS_VBIOS_ERR_EINVAL);
            }

            let ucode_ptr = r32(rom, ptr).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? as u64;
            let table = (adjust as u64)
                .checked_add(ucode_ptr)
                .ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
            if !range_ok(length, table, 6) {
                return Err(GCL_RS_VBIOS_ERR_EINVAL);
            }
            let tbl_ver = r8(rom, table).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
            let tbl_hdr = r8(rom, table + 1).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? as u64;
            let tbl_stride = r8(rom, table + 2).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? as u64;
            let tbl_entries = r8(rom, table + 3).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? as u64;
            if tbl_ver != 1 || tbl_hdr < 6 || tbl_stride < 6 {
                return Err(GCL_RS_VBIOS_ERR_EOPNOTSUPP);
            }
            let entries_off = table
                .checked_add(tbl_hdr)
                .ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
            let entries_bytes = tbl_stride
                .checked_mul(tbl_entries)
                .ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
            if !range_ok(length, entries_off, entries_bytes) {
                return Err(GCL_RS_VBIOS_ERR_EINVAL);
            }

            for j in 0..tbl_entries {
                let ent_off = entries_off + j * tbl_stride;
                if r8(rom, ent_off) == Some(app_id) {
                    let desc_rel = r32(rom, ent_off + 2).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? as u64;
                    let desc_off = (adjust as u64)
                        .checked_add(desc_rel)
                        .ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
                    let mut fw = parse_descriptor(rom, desc_off)?;
                    fw.image_off = fw
                        .image_off
                        .checked_add(image_base)
                        .ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
                    if fw.sig_off != 0 {
                        fw.sig_off = fw
                            .sig_off
                            .checked_add(image_base)
                            .ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
                    }
                    return Ok(fw);
                }
            }
        }
    }

    Err(GCL_RS_VBIOS_ERR_ENOENT)
}

/// Compute the byte offset of the PKC signature corresponding to `fuse_version`
/// in the packed signature array selected by bitmask `versions`.
pub fn fwsec_sig_offset(versions: u32, fuse_version: u32, sig_size: u32) -> Result<u32, u32> {
    if sig_size == 0 || fuse_version >= 16 || versions > 0xffff {
        return Err(GCL_RS_VBIOS_ERR_EINVAL);
    }
    if (versions & (1u32 << fuse_version)) == 0 {
        return Err(GCL_RS_VBIOS_ERR_ERANGE);
    }
    let mask = versions & ((1u32 << fuse_version) - 1);
    let n = mask.count_ones();
    n.checked_mul(sig_size)
        .ok_or(GCL_RS_VBIOS_ERR_EOVERFLOW)
}

/// Patch the FWSEC DMEM mapper V3 command buffer in-place to request FRTS
/// placement at `frts_offset` (4 KiB aligned).
pub fn fwsec_patch_frts(
    image: &mut [u8],
    fw: &GclRsVbiosFwsec,
    frts_offset: u64,
) -> Result<(), u32> {
    if frts_offset == 0
        || (frts_offset & 0xfff) != 0
        || (frts_offset >> 12) > (u32::MAX as u64)
        || (fw.image_size as usize) > image.len()
        || !range_ok(
            fw.image_size as u64,
            fw.data_off as u64,
            fw.dmem_size as u64,
        )
        || !range_ok(fw.dmem_size as u64, fw.interface_off as u64, 4)
    {
        return Err(GCL_RS_VBIOS_ERR_EINVAL);
    }

    let dmem_start = fw.data_off as usize;
    let dmem_end = dmem_start
        .checked_add(fw.dmem_size as usize)
        .ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
    let dmem = image
        .get_mut(dmem_start..dmem_end)
        .ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;

    let iface = fw.interface_off as u64;
    if r8(dmem, iface) != Some(1)
        || r8(dmem, iface + 1) != Some(4)
        || r8(dmem, iface + 2) != Some(8)
    {
        return Err(GCL_RS_VBIOS_ERR_EOPNOTSUPP);
    }
    let entries = r8(dmem, iface + 3).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? as u64;
    let mut off = iface + 4;
    if entries < 2 || !range_ok(fw.dmem_size as u64, off, entries * 8) {
        return Err(GCL_RS_VBIOS_ERR_EINVAL);
    }

    let mut mapper_off: Option<usize> = None;
    for _ in 0..entries {
        let entry_id = r32(dmem, off).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
        let dest = r32(dmem, off + 4).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
        if entry_id == 4 {
            if mapper_off.is_some() || !range_ok(fw.dmem_size as u64, dest as u64, 64) {
                return Err(GCL_RS_VBIOS_ERR_EINVAL);
            }
            mapper_off = Some(dest as usize);
        }
        off += 8;
    }

    let mapper = mapper_off.ok_or(GCL_RS_VBIOS_ERR_ENOENT)?;
    let mapper64 = mapper as u64;
    /* Only the audited V3 mapper layout is supported. */
    if r16(dmem, mapper64 + 4) != Some(3)
        || r16(dmem, mapper64 + 6).ok_or(GCL_RS_VBIOS_ERR_EINVAL)? < 64
    {
        return Err(GCL_RS_VBIOS_ERR_EOPNOTSUPP);
    }
    let cmd_off = r32(dmem, mapper64 + 8).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
    let cmd_size = r32(dmem, mapper64 + 12).ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
    if (cmd_size as usize) < FRTS_CMD_LEN
        || !range_ok(fw.dmem_size as u64, cmd_off as u64, cmd_size as u64)
    {
        return Err(GCL_RS_VBIOS_ERR_EINVAL);
    }

    let mut cmd = [0u8; FRTS_CMD_LEN];
    w32(&mut cmd, 0, 1);
    w32(&mut cmd, 4, 24);
    w32(&mut cmd, 20, 2);
    w32(&mut cmd, 24, 1);
    w32(&mut cmd, 28, 20);
    w32(&mut cmd, 32, (frts_offset >> 12) as u32);
    w32(&mut cmd, 36, 0x100);
    w32(&mut cmd, 40, 2);

    let cmd_start = cmd_off as usize;
    let cmd_end = cmd_start
        .checked_add(FRTS_CMD_LEN)
        .ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
    let dst = dmem
        .get_mut(cmd_start..cmd_end)
        .ok_or(GCL_RS_VBIOS_ERR_EINVAL)?;
    dst.copy_from_slice(&cmd);

    if !w32(dmem, mapper + 44, 0x15) {
        return Err(GCL_RS_VBIOS_ERR_EINVAL);
    }
    Ok(())
}

#[inline]
fn align_down(value: u64, align: u64) -> Result<u64, u32> {
    if align == 0 || (align & (align - 1)) != 0 || value < align {
        return Err(GCL_RS_VBIOS_ERR_EINVAL);
    }
    Ok(value & !(align - 1))
}

#[inline]
fn align_up(value: u64, align: u64) -> Result<u64, u32> {
    if align == 0 || (align & (align - 1)) != 0 {
        return Err(GCL_RS_VBIOS_ERR_EINVAL);
    }
    if value > u64::MAX - (align - 1) {
        return Err(GCL_RS_VBIOS_ERR_EOVERFLOW);
    }
    align_down(value + (align - 1), align)
}

#[inline]
fn sub_u64(value: u64, amount: u64) -> Result<u64, u32> {
    value.checked_sub(amount).ok_or(GCL_RS_VBIOS_ERR_ERANGE)
}

/// Compute WPR2 / FRTS / Booter / GSP / Heap / Non-WPR VRAM layout from
/// framebuffer bounds and firmware sizes.
pub fn compute_layout(input: &GclRsLayoutIn) -> Result<GclRsLayoutOut, u32> {
    if input.usable_fb == 0
        || input.vga_base == 0
        || input.frts_size == 0
        || input.boot_size == 0
        || input.image_size == 0
    {
        return Err(GCL_RS_VBIOS_ERR_EINVAL);
    }

    let mut reserved = input.vga_base;
    if input.mmu_lock_valid != 0 && input.mmu_lock_low < reserved {
        reserved = input.mmu_lock_low;
    }

    let wpr_end = align_down(reserved, 128 * 1024)?;
    let frts = sub_u64(wpr_end, input.frts_size)?;
    let boot = sub_u64(frts, input.boot_size)?;
    let boot = align_down(boot, 4096)?;
    let gsp = sub_u64(boot, input.image_size)?;
    let gsp = align_down(gsp, 64 * 1024)?;
    let nonwpr = align_up(input.nonwpr_size, 1024 * 1024)?;
    let meta = align_up(256, 1024 * 1024)?;
    let heap = align_up(input.heap_request, 1024 * 1024)?;
    let heap_off = sub_u64(gsp, heap)?;
    let heap_off = align_down(heap_off, 1024 * 1024)?;
    let wpr_start = sub_u64(heap_off, meta)?;
    let nonwpr_start = sub_u64(wpr_start, nonwpr)?;

    if nonwpr_start >= input.usable_fb
        || wpr_end > input.usable_fb
        || wpr_start >= wpr_end
        || gsp >= boot
        || boot >= frts
        || frts >= wpr_end
    {
        return Err(GCL_RS_VBIOS_ERR_ERANGE);
    }

    Ok(GclRsLayoutOut {
        reserved_top: reserved,
        wpr_end,
        frts_offset: frts,
        boot_offset: boot,
        gsp_offset: gsp,
        heap_offset: heap_off,
        heap_size: (gsp - heap_off) & !((1u64 << 20) - 1),
        wpr_start,
        nonwpr_start,
    })
}

/* ================================ C FFI Exports ================================ */

/// # Safety
/// If `rom` is non-null, it must be valid for reads of `length` bytes.
/// If `out` is non-null, it must be valid for writes of `GclRsVbiosFwsec`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_vbios_parse_fwsec(
    rom: *const u8,
    length: usize,
    app_id: u8,
    out: *mut GclRsVbiosFwsec,
) -> u32 {
    if rom.is_null() || out.is_null() || length > GCL_RS_VBIOS_MAX_ROM_LEN {
        return GCL_RS_VBIOS_ERR_EINVAL;
    }
    // SAFETY: Caller guarantees `out` is valid for writes.
    unsafe {
        *out = GclRsVbiosFwsec::default();
    }
    // SAFETY: Caller guarantees `rom` is valid for `length` bytes.
    let buf = unsafe { slice::from_raw_parts(rom, length) };
    match parse_vbios_fwsec(buf, app_id) {
        Ok(fw) => {
            // SAFETY: `out` was verified non-null above.
            unsafe {
                *out = fw;
            }
            GCL_RS_VBIOS_OK
        }
        Err(e) => e,
    }
}

/// # Safety
/// If `offset` is non-null, it must be valid for writes of `u32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_fwsec_sig_offset(
    versions: u32,
    fuse_version: u32,
    sig_size: u32,
    offset: *mut u32,
) -> u32 {
    if offset.is_null() {
        return GCL_RS_VBIOS_ERR_EINVAL;
    }
    match fwsec_sig_offset(versions, fuse_version, sig_size) {
        Ok(val) => {
            // SAFETY: Caller guarantees `offset` is valid for writes.
            unsafe {
                *offset = val;
            }
            GCL_RS_VBIOS_OK
        }
        Err(e) => e,
    }
}

/// # Safety
/// If `image` is non-null, it must be valid for reads and writes of `image_len` bytes.
/// If `fw` is non-null, it must be valid for reads of `GclRsVbiosFwsec`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_fwsec_patch_frts(
    image: *mut u8,
    image_len: usize,
    fw: *const GclRsVbiosFwsec,
    frts_offset: u64,
) -> u32 {
    if image.is_null() || fw.is_null() {
        return GCL_RS_VBIOS_ERR_EINVAL;
    }
    // SAFETY: Caller guarantees `fw` is valid for reads.
    let fw_ref = unsafe { &*fw };
    if (fw_ref.image_size as usize) > image_len {
        return GCL_RS_VBIOS_ERR_EINVAL;
    }
    // SAFETY: Caller guarantees `image` is valid for `image_len` bytes.
    let buf = unsafe { slice::from_raw_parts_mut(image, image_len) };
    match fwsec_patch_frts(buf, fw_ref, frts_offset) {
        Ok(()) => GCL_RS_VBIOS_OK,
        Err(e) => e,
    }
}

/// # Safety
/// `input` must be valid for reads of `GclRsLayoutIn` and `out` valid for writes
/// of `GclRsLayoutOut` when non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_layout_compute(
    input: *const GclRsLayoutIn,
    out: *mut GclRsLayoutOut,
) -> u32 {
    if input.is_null() || out.is_null() {
        return GCL_RS_VBIOS_ERR_EINVAL;
    }
    // SAFETY: Caller guarantees `input` is valid for reads.
    let inp = unsafe { &*input };
    match compute_layout(inp) {
        Ok(res) => {
            // SAFETY: Caller guarantees `out` is valid for writes.
            unsafe {
                *out = res;
            }
            GCL_RS_VBIOS_OK
        }
        Err(e) => e,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put_u16(buf: &mut [u8], off: usize, v: u16) {
        buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }

    fn put_u32(buf: &mut [u8], off: usize, v: u32) {
        buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    /// Build a minimal valid two-image PCI ROM (x86 base + 0xE0 extension with
    /// NPDE), BIT header + 0x70 token, ucode table, and FWSEC v3 descriptor.
    fn build_synthetic_v3_rom(with_nvgi: bool) -> (Vec<u8>, u32) {
        // Base x86 image: 0x0000..0x0400 (1024 bytes, 2 blocks of 512)
        // Ext 0xE0 image: 0x0400..0x2400 (8192 bytes, 16 blocks of 512)
        // adjust = ext - base = 0x400 - 0x400 = 0 (or let's place an intermediate
        // image at 0x400..0x600 so ext = 0x600, base = 0x400, adjust = 0x200!)
        let nvgi_prefix: usize = if with_nvgi { 0x2000 } else { 0 };
        let rom_len: usize = 0x2600;
        let mut buf = vec![0u8; nvgi_prefix + rom_len];

        if with_nvgi {
            // NVGI v3 header at 0
            put_u32(&mut buf, 0, NVGI_MAGIC);
            put_u32(&mut buf, 4, 3 << 8); // version = 3
            put_u32(&mut buf, 8, 0x100); // total = 0x100
            put_u32(&mut buf, 0x100, 0x200); // flash = 0x200 -> dir = 0x1200
            put_u32(&mut buf, 0x1200, RFRD_MAGIC);
            put_u32(&mut buf, 0x1208, nvgi_prefix as u32);
        }

        let r = &mut buf[nvgi_prefix..];

        // Image 0 (base x86, type 0x00): pos=0, bytes=0x400 (2*512), last=0
        put_u16(r, 0x00, 0xaa55);
        put_u16(r, 0x18, 0x40); // PCIR at 0x40
        put_u32(r, 0x40, PCIR_MAGIC);
        put_u16(r, 0x40 + 0x0a, 0x18); // PCIR len
        put_u16(r, 0x40 + 0x10, 2); // 2 * 512 = 0x400
        r[0x40 + 0x14] = 0x00; // code type = x86
        r[0x40 + 0x15] = 0x00; // not last

        // Image 1 (EFI, type 0x03): pos=0x400, PCIR says 0x400, NPDE trims to 0x200
        put_u16(r, 0x400, 0xaa55);
        put_u16(r, 0x418, 0x40); // PCIR at 0x440
        put_u32(r, 0x440, PCIR_MAGIC);
        put_u16(r, 0x440 + 0x0a, 0x18); // -> NPDE at (0x440+0x18+15)&!15 = 0x460
        put_u16(r, 0x440 + 0x10, 2); // 0x400
        r[0x440 + 0x14] = 0x03; // EFI
        r[0x440 + 0x15] = 0x80; // PCIR says last, NPDE overrides to 0
        // NPDE at 0x460
        put_u32(r, 0x460, NPDE_MAGIC);
        put_u16(r, 0x464, 0x0101); // rev 0x101
        put_u16(r, 0x466, 12); // ext_len > 10
        put_u16(r, 0x468, 1); // sub = 1 * 512 = 0x200
        r[0x46a] = 0x00; // not last

        // Image 2 (ext 0xE0): pos=0x600, bytes=0x2000 (16*512), last=0x80
        // adjust = ext(0x600) - base(0x400) = 0x200
        put_u16(r, 0x600, 0x4e56); // "VN"
        put_u16(r, 0x618, 0x20); // PCIR at 0x620
        put_u32(r, 0x620, NPDS_MAGIC);
        put_u16(r, 0x620 + 0x0a, 0x18);
        put_u16(r, 0x620 + 0x10, 16); // 16 * 512 = 0x2000
        r[0x620 + 0x14] = 0xe0;
        r[0x620 + 0x15] = 0x80; // last

        // BIT header at 0x100 (inside base image)
        put_u16(r, 0x100, BIT_HEADER_ID);
        put_u32(r, 0x102, BIT_SIGNATURE);
        r[0x108] = 12; // header size
        r[0x109] = 8; // token stride (>=8 -> u32 ptr)
        r[0x10a] = 1; // 1 token
        // Checksum byte at 0x10b so sum of 12 bytes == 0 mod 256
        let partial: u8 = r[0x100..0x10b].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        r[0x10b] = 0u8.wrapping_sub(partial);

        // Token 0 at 0x10c: id=0x70, ver=2, data_len=4, ptr=0x120
        r[0x10c] = 0x70;
        r[0x10d] = 2;
        put_u16(r, 0x10e, 4);
        put_u32(r, 0x110, 0x120);

        // Token data at 0x120: ucode table relative offset = 0x500 -> table = adjust(0x200) + 0x500 = 0x700
        put_u32(r, 0x120, 0x500);

        // Ucode table at 0x700: ver=1, hdr=6, stride=6, entries=2
        r[0x700] = 1;
        r[0x701] = 6;
        r[0x702] = 6;
        r[0x703] = 2;
        // Entry 0 at 0x706: app_id=0x11 (ignored)
        r[0x706] = 0x11;
        put_u32(r, 0x708, 0x0);
        // Entry 1 at 0x70c: app_id=0x85, desc_rel=0x600 -> desc_off = adjust(0x200) + 0x600 = 0x800
        r[0x70c] = GCL_RS_VBIOS_DEFAULT_FWSEC_APP;
        put_u32(r, 0x70e, 0x600);

        // FWSEC v3 descriptor at 0x800: size = 44 + 2*384 = 812 (0x32c)
        let desc_size: u32 = 44 + 2 * 384;
        let hdr: u32 = (desc_size << 16) | (3 << 8) | 1;
        put_u32(r, 0x800, hdr);
        put_u32(r, 0x804, 0x780); // stored -> image_size = 0x800
        put_u32(r, 0x808, 0x100); // pkc_off (needs +384 <= dmem_size)
        put_u32(r, 0x80c, 0x040); // interface_off
        put_u32(r, 0x810, 0x000); // imem_pa
        put_u32(r, 0x814, 0x400); // imem_size (= data_off)
        put_u32(r, 0x818, 0x1000); // imem_va
        put_u32(r, 0x81c, 0x000); // dmem_pa
        put_u32(r, 0x820, 0x380); // dmem_size (aligned to 0x400, data_off+0x400 = 0x800 <= image_size)
        put_u16(r, 0x824, 0x0004); // engine_mask
        r[0x826] = 5; // ucode_id
        r[0x827] = 2; // sig_count
        put_u16(r, 0x828, 0x0005); // sig_versions (bits 0 and 2 -> 2 sigs)

        (buf, nvgi_prefix as u32)
    }

    /// Build a minimal valid single-image PCI ROM with an FWSEC v2 descriptor.
    fn build_synthetic_v2_rom() -> Vec<u8> {
        let mut r = vec![0u8; 0x1400];
        // Single image at 0, bytes = 0x1400 (10*512), last = 0x80
        put_u16(&mut r, 0x00, 0xaa55);
        put_u16(&mut r, 0x18, 0x40);
        put_u32(&mut r, 0x40, PCIR_MAGIC);
        put_u16(&mut r, 0x40 + 0x0a, 0x18);
        put_u16(&mut r, 0x40 + 0x10, 10);
        r[0x40 + 0x14] = 0x00;
        r[0x40 + 0x15] = 0x80;

        // BIT header at 0x100 with stride=6 (u16 ptr)
        put_u16(&mut r, 0x100, BIT_HEADER_ID);
        put_u32(&mut r, 0x102, BIT_SIGNATURE);
        r[0x108] = 12;
        r[0x109] = 6;
        r[0x10a] = 1;
        let partial: u8 = r[0x100..0x10b].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        r[0x10b] = 0u8.wrapping_sub(partial);

        // Token 0 at 0x10c
        r[0x10c] = 0x70;
        r[0x10d] = 2;
        put_u16(&mut r, 0x10e, 4);
        put_u16(&mut r, 0x110, 0x120);

        // Ucode table pointer at 0x120 -> 0x200
        put_u32(&mut r, 0x120, 0x200);
        r[0x200] = 1;
        r[0x201] = 6;
        r[0x202] = 6;
        r[0x203] = 1;
        r[0x206] = GCL_RS_VBIOS_DEFAULT_FWSEC_APP;
        put_u32(&mut r, 0x208, 0x300);

        // FWSEC v2 descriptor at 0x300: size = 60
        let hdr: u32 = (60u32 << 16) | (2 << 8) | 1;
        put_u32(&mut r, 0x300, hdr);
        put_u32(&mut r, 0x304, 0x800); // stored -> image_size = 0x800
        put_u32(&mut r, 0x30c, 0); // must be 0
        put_u32(&mut r, 0x310, 0x20); // interface_off
        put_u32(&mut r, 0x314, 0x000); // imem_pa
        put_u32(&mut r, 0x318, 0x400); // imem_size
        put_u32(&mut r, 0x31c, 0x1000); // imem_va
        put_u32(&mut r, 0x320, 0x1100); // sec_base -> sec_pa = 0x100
        put_u32(&mut r, 0x324, 0x200); // sec_size -> ns_size = 0x200
        put_u32(&mut r, 0x328, 0x400); // data_off
        put_u32(&mut r, 0x32c, 0); // dmem_pa (must be 0)
        put_u32(&mut r, 0x330, 0x300); // dmem_size
        r
    }

    #[test]
    fn parse_v3_rom_plain_and_nvgi() {
        for with_nvgi in [false, true] {
            let (rom, base) = build_synthetic_v3_rom(with_nvgi);
            let fw = parse_vbios_fwsec(&rom, GCL_RS_VBIOS_DEFAULT_FWSEC_APP).unwrap();
            assert_eq!(fw.version, 3);
            assert_eq!(fw.image_off, base + 0x800 + 44 + 2 * 384);
            assert_eq!(fw.image_size, 0x800);
            assert_eq!(fw.imem_size, 0x400);
            assert_eq!(fw.data_off, 0x400);
            assert_eq!(fw.dmem_size, 0x380);
            assert_eq!(fw.pkc_off, 0x100);
            assert_eq!(fw.interface_off, 0x040);
            assert_eq!(fw.ucode_id, 5);
            assert_eq!(fw.engine_mask, 4);
            assert_eq!(fw.sig_count, 2);
            assert_eq!(fw.sig_versions, 0x0005);
            assert_eq!(fw.sig_off, base + 0x800 + 44);
            assert_eq!(fw.sig_bytes, 2 * 384);
        }
    }

    #[test]
    fn parse_v2_rom_generic_loader() {
        let rom = build_synthetic_v2_rom();
        let fw = parse_vbios_fwsec(&rom, GCL_RS_VBIOS_DEFAULT_FWSEC_APP).unwrap();
        assert_eq!(fw.version, 2);
        assert_eq!(fw.image_off, 0x300 + 60);
        assert_eq!(fw.image_size, 0x800);
        assert_eq!(fw.imem_size, 0x400);
        assert_eq!(fw.imem_sec_pa, 0x100);
        assert_eq!(fw.imem_sec_size, 0x200);
        assert_eq!(fw.imem_ns_size, 0x200);
        assert_eq!(fw.data_off, 0x400);
        assert_eq!(fw.dmem_size, 0x300);
        assert_eq!(fw.sig_off, 0);
    }

    #[test]
    fn reject_malformed_roms_and_chains() {
        // Empty / bad signature
        assert_eq!(parse_vbios_fwsec(&[], 0x85), Err(GCL_RS_VBIOS_ERR_EINVAL));
        assert_eq!(
            parse_vbios_fwsec(&[0x00; 64], 0x85),
            Err(GCL_RS_VBIOS_ERR_EINVAL)
        );

        // Bad NVGI version -> EOPNOTSUPP
        let (mut rom, _) = build_synthetic_v3_rom(true);
        put_u32(&mut rom, 4, 2 << 8);
        assert_eq!(
            parse_vbios_fwsec(&rom, 0x85),
            Err(GCL_RS_VBIOS_ERR_EOPNOTSUPP)
        );

        // Missing RFRD magic -> EINVAL
        let (mut rom, _) = build_synthetic_v3_rom(true);
        put_u32(&mut rom, 0x1200, 0xdead_beef);
        assert_eq!(parse_vbios_fwsec(&rom, 0x85), Err(GCL_RS_VBIOS_ERR_EINVAL));

        // Corrupt BIT checksum -> skipped -> ENOENT
        let (mut rom, _) = build_synthetic_v3_rom(false);
        rom[0x10b] ^= 0x01;
        assert_eq!(parse_vbios_fwsec(&rom, 0x85), Err(GCL_RS_VBIOS_ERR_ENOENT));

        // Different app_id not present -> ENOENT
        let (rom, _) = build_synthetic_v3_rom(false);
        assert_eq!(parse_vbios_fwsec(&rom, 0x99), Err(GCL_RS_VBIOS_ERR_ENOENT));

        // Unsupported descriptor version (v4) -> EOPNOTSUPP
        let (mut rom, _) = build_synthetic_v3_rom(false);
        let desc_size: u32 = 44 + 2 * 384;
        put_u32(&mut rom, 0x800, (desc_size << 16) | (4 << 8) | 1);
        assert_eq!(
            parse_vbios_fwsec(&rom, 0x85),
            Err(GCL_RS_VBIOS_ERR_EOPNOTSUPP)
        );

        // Signature count mismatch -> EINVAL
        let (mut rom, _) = build_synthetic_v3_rom(false);
        rom[0x827] = 1;
        assert_eq!(parse_vbios_fwsec(&rom, 0x85), Err(GCL_RS_VBIOS_ERR_EINVAL));

        // Oversized ROM (> 1 MiB) -> EINVAL
        let huge = vec![0u8; GCL_RS_VBIOS_MAX_ROM_LEN + 1];
        assert_eq!(parse_vbios_fwsec(&huge, 0x85), Err(GCL_RS_VBIOS_ERR_EINVAL));
    }

    #[test]
    fn expansion_npde_short_len_and_chain_limit() {
        // Test NPDE with ext_len == 10 and sub < bytes clears `last`
        let mut r = vec![0u8; 0x600];
        put_u16(&mut r, 0x00, 0xaa55);
        put_u16(&mut r, 0x18, 0x40);
        put_u32(&mut r, 0x40, PCIR_MAGIC);
        put_u16(&mut r, 0x40 + 0x0a, 0x18);
        put_u16(&mut r, 0x40 + 0x10, 2); // 0x400
        r[0x40 + 0x14] = 0x00;
        r[0x40 + 0x15] = 0x80; // last=0x80, cleared by NPDE sub(0x200) < bytes(0x400)
        put_u32(&mut r, 0x60, NPDE_MAGIC);
        put_u16(&mut r, 0x64, 0x0100);
        put_u16(&mut r, 0x66, 10);
        put_u16(&mut r, 0x68, 1); // 0x200

        // Second image at 0x200 (ext 0xE0)
        put_u16(&mut r, 0x200, 0xbb77);
        put_u16(&mut r, 0x218, 0x20);
        put_u32(&mut r, 0x220, RGIS_MAGIC);
        put_u16(&mut r, 0x220 + 0x0a, 0x18);
        put_u16(&mut r, 0x220 + 0x10, 2); // 0x400
        r[0x220 + 0x14] = 0xe0;
        r[0x220 + 0x15] = 0x80;
        assert_eq!(parse_expansion(&r), Ok(0));

        // More than 8 images -> EINVAL
        let mut chain = vec![0u8; 9 * 0x200];
        for i in 0..9 {
            let p = i * 0x200;
            put_u16(&mut chain, p, 0xaa55);
            put_u16(&mut chain, p + 0x18, 0x20);
            put_u32(&mut chain, p + 0x20, PCIR_MAGIC);
            put_u16(&mut chain, p + 0x20 + 0x0a, 0x18);
            put_u16(&mut chain, p + 0x20 + 0x10, 1);
            chain[p + 0x20 + 0x15] = if i == 8 { 0x80 } else { 0x00 };
        }
        assert_eq!(parse_expansion(&chain), Err(GCL_RS_VBIOS_ERR_EINVAL));
    }

    #[test]
    fn sig_offset_selection_and_bounds() {
        // versions = 0b10101 (bits 0, 2, 4)
        assert_eq!(fwsec_sig_offset(0b10101, 0, 384), Ok(0));
        assert_eq!(fwsec_sig_offset(0b10101, 2, 384), Ok(384));
        assert_eq!(fwsec_sig_offset(0b10101, 4, 384), Ok(768));
        // Unset bit -> ERANGE
        assert_eq!(
            fwsec_sig_offset(0b10101, 1, 384),
            Err(GCL_RS_VBIOS_ERR_ERANGE)
        );
        // Invalid args -> EINVAL
        assert_eq!(fwsec_sig_offset(0b1, 0, 0), Err(GCL_RS_VBIOS_ERR_EINVAL));
        assert_eq!(fwsec_sig_offset(0b1, 16, 384), Err(GCL_RS_VBIOS_ERR_EINVAL));
        assert_eq!(
            fwsec_sig_offset(0x1_0000, 0, 384),
            Err(GCL_RS_VBIOS_ERR_EINVAL)
        );
        // Overflow -> EOVERFLOW
        assert_eq!(
            fwsec_sig_offset(0b11, 1, u32::MAX),
            Ok(u32::MAX)
        );
        assert_eq!(
            fwsec_sig_offset(0b111, 2, u32::MAX / 2 + 1),
            Err(GCL_RS_VBIOS_ERR_EOVERFLOW)
        );
    }

    #[test]
    fn patch_frts_valid_and_errors() {
        let fw = GclRsVbiosFwsec {
            image_size: 0x800,
            data_off: 0x400,
            dmem_size: 0x400,
            interface_off: 0x020,
            ..GclRsVbiosFwsec::default()
        };
        let mut image = vec![0u8; 0x800];
        let dmem = &mut image[0x400..0x800];
        // Interface header at 0x20: ver=1, hdr=4, stride=8, entries=2
        dmem[0x20] = 1;
        dmem[0x21] = 4;
        dmem[0x22] = 8;
        dmem[0x23] = 2;
        // Entry 0: id=1 (ignored)
        put_u32(dmem, 0x24, 1);
        put_u32(dmem, 0x28, 0x100);
        // Entry 1: id=4 (mapper) at 0x100
        put_u32(dmem, 0x2c, 4);
        put_u32(dmem, 0x30, 0x100);
        // Mapper V3 at 0x100: version=3, size=64, cmd_off=0x200, cmd_size=0x40
        put_u16(dmem, 0x104, 3);
        put_u16(dmem, 0x106, 64);
        put_u32(dmem, 0x108, 0x200);
        put_u32(dmem, 0x10c, 0x40);

        let frts_off: u64 = 0x0000_0005_fef0_0000;
        assert_eq!(fwsec_patch_frts(&mut image, &fw, frts_off), Ok(()));

        let dmem = &image[0x400..0x800];
        assert_eq!(r32(dmem, 0x100 + 44), Some(0x15));
        assert_eq!(r32(dmem, 0x200), Some(1));
        assert_eq!(r32(dmem, 0x204), Some(24));
        assert_eq!(r32(dmem, 0x200 + 20), Some(2));
        assert_eq!(r32(dmem, 0x200 + 24), Some(1));
        assert_eq!(r32(dmem, 0x200 + 28), Some(20));
        assert_eq!(r32(dmem, 0x200 + 32), Some((frts_off >> 12) as u32));
        assert_eq!(r32(dmem, 0x200 + 36), Some(0x100));
        assert_eq!(r32(dmem, 0x200 + 40), Some(2));

        // Unaligned FRTS offset -> EINVAL
        assert_eq!(
            fwsec_patch_frts(&mut image, &fw, frts_off + 1),
            Err(GCL_RS_VBIOS_ERR_EINVAL)
        );
        // Unsupported mapper version -> EOPNOTSUPP
        put_u16(&mut image[0x400..0x800], 0x104, 2);
        assert_eq!(
            fwsec_patch_frts(&mut image, &fw, frts_off),
            Err(GCL_RS_VBIOS_ERR_EOPNOTSUPP)
        );
        // Missing mapper entry -> ENOENT
        put_u32(&mut image[0x400..0x800], 0x2c, 9);
        assert_eq!(
            fwsec_patch_frts(&mut image, &fw, frts_off),
            Err(GCL_RS_VBIOS_ERR_ENOENT)
        );
    }

    #[test]
    fn layout_compute_valid_and_edge_cases() {
        let inp = GclRsLayoutIn {
            usable_fb: 0x0000_0006_0000_0000, // 24 GiB
            vga_base: 0x0000_0005_fff0_0000,
            mmu_lock_valid: 1,
            _pad0: 0,
            mmu_lock_low: 0x0000_0005_ffe0_0000,
            frts_size: 0x0010_0000,     // 1 MiB
            boot_size: 0x0002_0000,     // 128 KiB
            image_size: 0x0240_0000,    // 36 MiB
            nonwpr_size: 0x0020_0000,   // 2 MiB
            heap_request: 0x0800_0000,  // 128 MiB
        };
        let out = compute_layout(&inp).unwrap();
        assert_eq!(out.reserved_top, inp.mmu_lock_low);
        assert_eq!(out.wpr_end, 0x0000_0005_ffe0_0000);
        assert_eq!(out.frts_offset, 0x0000_0005_ffd0_0000);
        assert_eq!(out.boot_offset, 0x0000_0005_ffce_0000);
        assert_eq!(out.gsp_offset, 0x0000_0005_fd8e_0000);
        assert!(out.nonwpr_start < out.wpr_start);
        assert!(out.wpr_start < out.heap_offset);
        assert!(out.heap_offset < out.gsp_offset);
        assert!(out.gsp_offset < out.boot_offset);
        assert!(out.boot_offset < out.frts_offset);
        assert!(out.frts_offset < out.wpr_end);
        assert_eq!(out.heap_size, (out.gsp_offset - out.heap_offset) & !((1u64 << 20) - 1));

        // Zero usable_fb -> EINVAL
        let mut bad = inp;
        bad.usable_fb = 0;
        assert_eq!(compute_layout(&bad), Err(GCL_RS_VBIOS_ERR_EINVAL));

        // Zero nonwpr_size -> EINVAL (matches align_up(0, 1MB) behavior)
        let mut bad = inp;
        bad.nonwpr_size = 0;
        assert_eq!(compute_layout(&bad), Err(GCL_RS_VBIOS_ERR_EINVAL));

        // Overflow on heap_request -> EOVERFLOW
        let mut bad = inp;
        bad.heap_request = u64::MAX;
        assert_eq!(compute_layout(&bad), Err(GCL_RS_VBIOS_ERR_EOVERFLOW));

        // Underflow when frts_size > wpr_end -> ERANGE
        let mut bad = inp;
        bad.frts_size = inp.mmu_lock_low + 0x1000;
        assert_eq!(compute_layout(&bad), Err(GCL_RS_VBIOS_ERR_ERANGE));
    }

    #[test]
    fn ffi_null_pointer_guards() {
        let mut fw = GclRsVbiosFwsec::default();
        let mut off: u32 = 0;
        let mut lout = GclRsLayoutOut::default();
        let lin = GclRsLayoutIn::default();
        unsafe {
            assert_eq!(
                gcl_rs_vbios_parse_fwsec(core::ptr::null(), 16, 0x85, &mut fw),
                GCL_RS_VBIOS_ERR_EINVAL
            );
            assert_eq!(
                gcl_rs_fwsec_sig_offset(1, 0, 384, core::ptr::null_mut()),
                GCL_RS_VBIOS_ERR_EINVAL
            );
            assert_eq!(
                gcl_rs_fwsec_patch_frts(core::ptr::null_mut(), 0, &fw, 0x1000),
                GCL_RS_VBIOS_ERR_EINVAL
            );
            assert_eq!(
                gcl_rs_layout_compute(core::ptr::null(), &mut lout),
                GCL_RS_VBIOS_ERR_EINVAL
            );
            assert_eq!(
                gcl_rs_layout_compute(&lin, core::ptr::null_mut()),
                GCL_RS_VBIOS_ERR_EINVAL
            );
            assert_eq!(
                gcl_rs_fwsec_sig_offset(0b101, 2, 384, &mut off),
                GCL_RS_VBIOS_OK
            );
            assert_eq!(off, 384);
        }
    }
}
