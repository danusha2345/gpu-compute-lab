// SPDX-License-Identifier: GPL-2.0-only
//! Panic-free `no_std` NVIDIA 610.43.03 firmware/prep parser, ELF64 section
//! extractor, SEC2 Booter validator & signature patcher, 4-level radix tree
//! planner/serializer, boot descriptor (v4/v5) parser, and WPR metadata packer.
//!
//! Shared between the Windows KMDF driver (`win/gcl_kmdf/gpu_unlock/prep_610.c`
//! and `firmware_610.c`, compiled via `kernel/policy.rs` into `gcl_policy.obj`)
//! and host `cargo test --test pci_policy`.

use core::slice;

use crate::unlock_policy::GclRsUnlockBooterExpect;
use crate::vbios_610::GclRsLayoutOut;

pub const GCL_RS_FW_OK: u32 = 0;
pub const GCL_RS_FW_ERR_EINVAL: u32 = 1;
pub const GCL_RS_FW_ERR_EOPNOTSUPP: u32 = 2;
pub const GCL_RS_FW_ERR_ENOENT: u32 = 3;
pub const GCL_RS_FW_ERR_ERANGE: u32 = 4;
pub const GCL_RS_FW_ERR_EOVERFLOW: u32 = 5;

pub const GCL_RS_FW_WPR_META_SIZE: usize = 256;
pub const GCL_RS_FW_WPR_META_MAGIC: u64 = 0xdc3a_ae21_371a_60b3;
pub const GCL_RS_FW_RADIX_PAGE: usize = 4096;
pub const GCL_RS_FW_BOOTER_MAGIC: u32 = 0x314c_5442;
pub const GCL_RS_FW_MAX_GSP_IMAGE: u64 = 128u64 << 20;
pub const GCL_RS_FW_SIG_SPAN_SIZE: u64 = 4096;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsBooterHdr {
    pub os_code_off: u32,
    pub os_code_size: u32,
    pub os_data_off: u32,
    pub os_data_size: u32,
    pub num_apps: u32,
    pub app_code_off: u32,
    pub app_code_size: u32,
    pub app_data_off: u32,
    pub app_data_size: u32,
    pub patch_loc: u32,
    pub ucode_id: u32,
    pub engine_id: u32,
    pub num_sigs: u32,
    pub sig_bytes: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsSpan {
    pub offset: u64,
    pub size: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsRadixPlan {
    pub pages: [u64; 4],
    pub table_pages: u64,
    pub table_bytes: u64,
    pub data_bytes: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsBootDesc {
    pub code_offset: u32,
    pub data_offset: u32,
    pub manifest_offset: u32,
    pub image_size: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GclRsWprArgs {
    pub fb_size: u64,
    pub vga_offset: u64,
    pub frts_size: u64,
    pub signature_dma: u64,
    pub signature_size: u64,
    pub radix_dma: u64,
    pub image_size: u64,
    pub boot_dma: u64,
    pub boot: GclRsBootDesc,
}

#[inline]
fn r16(buf: &[u8], off: usize) -> Option<u16> {
    let end = off.checked_add(2)?;
    let b = buf.get(off..end)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

#[inline]
fn r32(buf: &[u8], off: usize) -> Option<u32> {
    let end = off.checked_add(4)?;
    let b = buf.get(off..end)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

#[inline]
fn r64(buf: &[u8], off: usize) -> Option<u64> {
    let end = off.checked_add(8)?;
    let b = buf.get(off..end)?;
    Some(u64::from_le_bytes([
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
    ]))
}

#[inline]
fn w64(buf: &mut [u8], off: usize, value: u64) {
    if let Some(dst) = buf.get_mut(off..off + 8) {
        dst.copy_from_slice(&value.to_le_bytes());
    }
}

/// Convert SEC2 fuse register value to Booter signature index input (0..=16).
#[inline]
pub fn fuse_version(raw: u32) -> u32 {
    let value = raw & 0xffff;
    if value == 0 {
        0
    } else {
        32 - value.leading_zeros()
    }
}

/// Patch the selected Booter signature into `image` at `hdr.patch_loc`.
pub fn booter_patch(
    image: &mut [u8],
    hdr: &GclRsBooterHdr,
    signatures: &[u8],
    fuse_ver: u32,
) -> Result<(), u32> {
    if hdr.num_apps != 1 || hdr.num_sigs == 0 {
        return Err(GCL_RS_FW_ERR_EINVAL);
    }
    let sig_bytes = u32::try_from(signatures.len()).map_err(|_| GCL_RS_FW_ERR_EINVAL)?;
    if sig_bytes != hdr.sig_bytes || sig_bytes % hdr.num_sigs != 0 {
        return Err(GCL_RS_FW_ERR_EINVAL);
    }
    let sig_size = sig_bytes / hdr.num_sigs;
    let image_size = u32::try_from(image.len()).map_err(|_| GCL_RS_FW_ERR_EINVAL)?;
    if sig_size == 0 || image_size < hdr.patch_loc || image_size - hdr.patch_loc < sig_size {
        return Err(GCL_RS_FW_ERR_EINVAL);
    }
    let index = if hdr.num_sigs > 1 {
        if fuse_ver >= hdr.num_sigs {
            return Err(GCL_RS_FW_ERR_ERANGE);
        }
        hdr.num_sigs - 1 - fuse_ver
    } else {
        0
    };
    let src_off = (index as usize)
        .checked_mul(sig_size as usize)
        .ok_or(GCL_RS_FW_ERR_EINVAL)?;
    let dst_off = hdr.patch_loc as usize;
    let len = sig_size as usize;
    let src = signatures
        .get(src_off..src_off.checked_add(len).ok_or(GCL_RS_FW_ERR_EINVAL)?)
        .ok_or(GCL_RS_FW_ERR_EINVAL)?;
    let dst = image
        .get_mut(dst_off..dst_off.checked_add(len).ok_or(GCL_RS_FW_ERR_EINVAL)?)
        .ok_or(GCL_RS_FW_ERR_EINVAL)?;
    dst.copy_from_slice(src);
    Ok(())
}

/// Locate a unique named section inside a 64-bit little-endian ELF image.
pub fn elf_section(elf: &[u8], name: &[u8]) -> Result<GclRsSpan, u32> {
    let length = elf.len() as u64;
    if elf.len() < 64 {
        return Err(GCL_RS_FW_ERR_EINVAL);
    }
    if elf[0] != 0x7f || elf[1] != b'E' || elf[2] != b'L' || elf[3] != b'F' {
        return Err(GCL_RS_FW_ERR_EINVAL);
    }
    if elf[4] != 2
        || elf[5] != 1
        || elf[6] != 1
        || r32(elf, 20) != Some(1)
        || r16(elf, 52) != Some(64)
    {
        return Err(GCL_RS_FW_ERR_EINVAL);
    }
    let shoff = r64(elf, 40).ok_or(GCL_RS_FW_ERR_EINVAL)?;
    let shentsize = r16(elf, 58).ok_or(GCL_RS_FW_ERR_EINVAL)?;
    let shnum = r16(elf, 60).ok_or(GCL_RS_FW_ERR_EINVAL)?;
    let shstrndx = r16(elf, 62).ok_or(GCL_RS_FW_ERR_EINVAL)?;
    if shentsize != 64 || shnum == 0 || shstrndx >= shnum {
        return Err(GCL_RS_FW_ERR_EINVAL);
    }
    let sh_table_bytes = (shnum as u64) * (shentsize as u64);
    if shoff > length || sh_table_bytes > length - shoff {
        return Err(GCL_RS_FW_ERR_EINVAL);
    }
    let shstr_hdr = usize::try_from(shoff + (shstrndx as u64) * (shentsize as u64))
        .map_err(|_| GCL_RS_FW_ERR_EINVAL)?;
    let shstr_off = r64(elf, shstr_hdr + 24).ok_or(GCL_RS_FW_ERR_EINVAL)?;
    let shstr_size = r64(elf, shstr_hdr + 32).ok_or(GCL_RS_FW_ERR_EINVAL)?;
    if shstr_off > length || shstr_size > length - shstr_off {
        return Err(GCL_RS_FW_ERR_EINVAL);
    }
    let shstr_start = usize::try_from(shstr_off).map_err(|_| GCL_RS_FW_ERR_EINVAL)?;
    let shstr_end = usize::try_from(shstr_off + shstr_size).map_err(|_| GCL_RS_FW_ERR_EINVAL)?;
    let shstr = elf
        .get(shstr_start..shstr_end)
        .ok_or(GCL_RS_FW_ERR_EINVAL)?;

    let mut found: Option<GclRsSpan> = None;
    for i in 0..shnum {
        let sh = usize::try_from(shoff + (i as u64) * (shentsize as u64))
            .map_err(|_| GCL_RS_FW_ERR_EINVAL)?;
        let name_off = r32(elf, sh).ok_or(GCL_RS_FW_ERR_EINVAL)? as u64;
        let off = r64(elf, sh + 24).ok_or(GCL_RS_FW_ERR_EINVAL)?;
        let size = r64(elf, sh + 32).ok_or(GCL_RS_FW_ERR_EINVAL)?;

        if name_off >= shstr_size {
            return Err(GCL_RS_FW_ERR_EINVAL);
        }
        let tail = shstr
            .get(name_off as usize..)
            .ok_or(GCL_RS_FW_ERR_EINVAL)?;
        let nul_pos = tail
            .iter()
            .position(|&b| b == 0)
            .ok_or(GCL_RS_FW_ERR_EINVAL)?;
        if &tail[..nul_pos] != name {
            continue;
        }
        if found.is_some() || off > length || size > length - off {
            return Err(GCL_RS_FW_ERR_EINVAL);
        }
        found = Some(GclRsSpan { offset: off, size });
    }
    found.ok_or(GCL_RS_FW_ERR_ENOENT)
}

/// Compute 4-level 4 KiB radix tree dimensions for a firmware image of `size` bytes.
pub fn radix_plan(size: u64) -> Result<GclRsRadixPlan, u32> {
    if size == 0 {
        return Err(GCL_RS_FW_ERR_EINVAL);
    }
    let page_mask = (GCL_RS_FW_RADIX_PAGE as u64) - 1;
    if size > u64::MAX - page_mask {
        return Err(GCL_RS_FW_ERR_EOVERFLOW);
    }
    let mut pages = [0u64; 4];
    pages[3] = (size + page_mask) >> 12;
    let mut level = 3usize;
    while level > 0 {
        pages[level - 1] = ((pages[level] - 1) >> 9) + 1;
        level -= 1;
    }
    if pages[0] != 1 {
        return Err(GCL_RS_FW_ERR_ERANGE);
    }
    let tables = pages[0] + pages[1] + pages[2];
    Ok(GclRsRadixPlan {
        pages,
        table_pages: tables,
        table_bytes: tables << 12,
        data_bytes: pages[3] << 12,
    })
}

/// Parse a pinned v4 (GA100, 76-byte) or v5 (84-byte) GSP boot descriptor.
pub fn boot_desc_parse(data: &[u8], image_size: u32) -> Result<GclRsBootDesc, u32> {
    const RANGES: [usize; 5] = [1, 3, 8, 10, 12];

    // GA100's unchanged v4 monitor descriptor has no manifest or image-size
    // fields. Keep this exact pinned geometry distinct from the v5 parser.
    if data.len() == 76 && image_size == 4096 && r32(data, 0) == Some(4) {
        if r32(data, 4) != Some(0)
            || r32(data, 8) != Some(1160)
            || r32(data, 12) != Some(1160)
            || r32(data, 16) != Some(16)
        {
            return Err(GCL_RS_FW_ERR_EINVAL);
        }
        for j in 5..19 {
            if r32(data, j * 4) != Some(0) {
                return Err(GCL_RS_FW_ERR_EINVAL);
            }
        }
        return Ok(GclRsBootDesc {
            code_offset: 0,
            data_offset: 1160,
            manifest_offset: 0,
            image_size,
        });
    }

    if data.len() != 84
        || image_size == 0
        || r32(data, 0) != Some(5)
        || r32(data, 56) != Some(1)
        || r32(data, 76) != Some(image_size)
        || r32(data, 80) != Some(0)
    {
        return Err(GCL_RS_FW_ERR_EINVAL);
    }
    for r in RANGES {
        let off = r32(data, r * 4).ok_or(GCL_RS_FW_ERR_EINVAL)?;
        let len = r32(data, (r + 1) * 4).ok_or(GCL_RS_FW_ERR_EINVAL)?;
        if len == 0 || off > image_size || len > image_size - off {
            return Err(GCL_RS_FW_ERR_ERANGE);
        }
    }
    // This path doesn't boot a secure partition, load ITCM, or enable SMP.
    for i in 5..=7 {
        if r32(data, i * 4) != Some(0) {
            return Err(GCL_RS_FW_ERR_EOPNOTSUPP);
        }
    }
    for i in 15..=18 {
        if r32(data, i * 4) != Some(0) {
            return Err(GCL_RS_FW_ERR_EOPNOTSUPP);
        }
    }
    Ok(GclRsBootDesc {
        manifest_offset: r32(data, 32).ok_or(GCL_RS_FW_ERR_EINVAL)?,
        data_offset: r32(data, 40).ok_or(GCL_RS_FW_ERR_EINVAL)?,
        code_offset: r32(data, 48).ok_or(GCL_RS_FW_ERR_EINVAL)?,
        image_size,
    })
}

/// Serialize one 4 KiB radix table page of 4 KiB-aligned device DMA addresses.
pub fn radix_page(out: &mut [u8], children: &[u64]) -> Result<(), u32> {
    if out.len() < GCL_RS_FW_RADIX_PAGE
        || children.is_empty()
        || children.len() > GCL_RS_FW_RADIX_PAGE / 8
    {
        return Err(GCL_RS_FW_ERR_EINVAL);
    }
    let page_mask = (GCL_RS_FW_RADIX_PAGE as u64) - 1;
    for &addr in children {
        if (addr & page_mask) != 0 {
            return Err(GCL_RS_FW_ERR_EINVAL);
        }
    }
    out[..GCL_RS_FW_RADIX_PAGE].fill(0);
    for (i, &addr) in children.iter().enumerate() {
        w64(out, i * 8, addr);
    }
    Ok(())
}

/// Validate WPR2 layout invariants and serialize the 256-byte WPR metadata block.
pub fn wpr_meta_pack(
    out: &mut [u8],
    layout: &GclRsLayoutOut,
    a: &GclRsWprArgs,
) -> Result<(), u32> {
    if out.len() < GCL_RS_FW_WPR_META_SIZE
        || a.signature_size == 0
        || a.image_size == 0
        || a.boot.image_size == 0
        || a.fb_size == 0
        || a.frts_size == 0
        || a.vga_offset >= a.fb_size
        || a.boot.code_offset >= a.boot.image_size
        || a.boot.data_offset >= a.boot.image_size
        || a.boot.manifest_offset >= a.boot.image_size
        || (a.radix_dma & 4095) != 0
        || (a.boot_dma & 4095) != 0
        || layout.nonwpr_start >= layout.wpr_start
        || layout.wpr_start >= layout.heap_offset
        || layout.heap_offset >= layout.gsp_offset
        || layout.heap_size > layout.gsp_offset - layout.heap_offset
        || layout.gsp_offset >= layout.boot_offset
        || a.image_size > layout.boot_offset - layout.gsp_offset
        || layout.boot_offset >= layout.frts_offset
        || (a.boot.image_size as u64) > layout.frts_offset - layout.boot_offset
        || layout.frts_offset >= layout.wpr_end
        || a.frts_size != layout.wpr_end - layout.frts_offset
        || layout.wpr_end > a.vga_offset
    {
        return Err(GCL_RS_FW_ERR_EINVAL);
    }

    out[..GCL_RS_FW_WPR_META_SIZE].fill(0);
    w64(out, 0, GCL_RS_FW_WPR_META_MAGIC);
    w64(out, 8, 1);
    w64(out, 16, a.radix_dma);
    w64(out, 24, a.image_size);
    w64(out, 32, a.boot_dma);
    w64(out, 40, a.boot.image_size as u64);
    w64(out, 48, a.boot.code_offset as u64);
    w64(out, 56, a.boot.data_offset as u64);
    w64(out, 64, a.boot.manifest_offset as u64);
    w64(out, 72, a.signature_dma);
    w64(out, 80, a.signature_size);
    w64(out, 88, layout.nonwpr_start);
    w64(out, 96, layout.nonwpr_start);
    w64(out, 104, layout.wpr_start - layout.nonwpr_start);
    w64(out, 112, layout.wpr_start);
    w64(out, 120, layout.heap_offset);
    w64(out, 128, layout.heap_size);
    w64(out, 136, layout.gsp_offset);
    w64(out, 144, layout.boot_offset);
    w64(out, 152, layout.frts_offset);
    w64(out, 160, a.frts_size);
    w64(out, 168, layout.wpr_end);
    w64(out, 176, a.fb_size);
    w64(out, 184, a.vga_offset);
    w64(out, 192, a.fb_size - a.vga_offset);
    Ok(())
}

/// Build the Falcon DMA command word for IMEM/DMEM transfers.
#[inline]
pub fn dma_cmd(imem: bool, secure: bool) -> u32 {
    let mut cmd = 6u32 << 8;
    if imem {
        cmd |= (1u32 << 4) | if secure { 1u32 << 2 } else { 0 };
    }
    cmd
}

/// Validate a signed SEC2 Booter firmware blob against family expectations and
/// decode its 56-byte `GclRsBooterHdr`.
pub fn validate_booter(
    data: &[u8],
    expect: &GclRsUnlockBooterExpect,
) -> Result<GclRsBooterHdr, u32> {
    if data.len() < 72 {
        return Err(GCL_RS_FW_ERR_EINVAL);
    }
    let magic = r32(data, 0).ok_or(GCL_RS_FW_ERR_EINVAL)?;
    let version = r32(data, 4).ok_or(GCL_RS_FW_ERR_EINVAL)?;
    if magic != GCL_RS_FW_BOOTER_MAGIC || version != 1 {
        return Err(GCL_RS_FW_ERR_EINVAL);
    }
    let hdr = GclRsBooterHdr {
        os_code_off: r32(data, 8).ok_or(GCL_RS_FW_ERR_EINVAL)?,
        os_code_size: r32(data, 12).ok_or(GCL_RS_FW_ERR_EINVAL)?,
        os_data_off: r32(data, 16).ok_or(GCL_RS_FW_ERR_EINVAL)?,
        os_data_size: r32(data, 20).ok_or(GCL_RS_FW_ERR_EINVAL)?,
        num_apps: r32(data, 24).ok_or(GCL_RS_FW_ERR_EINVAL)?,
        app_code_off: r32(data, 28).ok_or(GCL_RS_FW_ERR_EINVAL)?,
        app_code_size: r32(data, 32).ok_or(GCL_RS_FW_ERR_EINVAL)?,
        app_data_off: r32(data, 36).ok_or(GCL_RS_FW_ERR_EINVAL)?,
        app_data_size: r32(data, 40).ok_or(GCL_RS_FW_ERR_EINVAL)?,
        patch_loc: r32(data, 44).ok_or(GCL_RS_FW_ERR_EINVAL)?,
        ucode_id: r32(data, 48).ok_or(GCL_RS_FW_ERR_EINVAL)?,
        engine_id: r32(data, 52).ok_or(GCL_RS_FW_ERR_EINVAL)?,
        num_sigs: r32(data, 56).ok_or(GCL_RS_FW_ERR_EINVAL)?,
        sig_bytes: r32(data, 60).ok_or(GCL_RS_FW_ERR_EINVAL)?,
    };
    let image_size = r32(data, 64).ok_or(GCL_RS_FW_ERR_EINVAL)?;
    let sig_bytes = r32(data, 68).ok_or(GCL_RS_FW_ERR_EINVAL)?;

    let expected_total = 72u64 + (image_size as u64) + (sig_bytes as u64);
    if hdr.ucode_id == 0
        || hdr.num_apps != 1
        || sig_bytes != hdr.sig_bytes
        || image_size != expect.image_size
        || (data.len() as u64) != expected_total
    {
        return Err(GCL_RS_FW_ERR_EINVAL);
    }

    // Keep the signed GA100, GA10x, AD10x, and TU10x production geometries distinct.
    if hdr.ucode_id != expect.ucode_id
        || hdr.engine_id != 1
        || hdr.num_sigs != expect.num_sigs
        || sig_bytes != expect.sig_bytes
        || hdr.os_code_off != 0
        || hdr.os_code_size != 256
        || hdr.os_data_off != expect.os_data_off
        || hdr.os_data_size != expect.os_data_size
        || hdr.app_code_off != 256
        || hdr.app_code_size != expect.app_code_size
        || hdr.app_data_off != 256
        || hdr.app_data_size != 0
        || hdr.patch_loc != expect.patch_loc
    {
        return Err(GCL_RS_FW_ERR_EINVAL);
    }

    Ok(hdr)
}

/// Extract `.fwimage` and signature sections from a GSP ELF, verify their size
/// bounds, and compute the 4-level radix tree plan.
pub fn parse_gsp_elf(
    elf: &[u8],
    sig_section: &[u8],
) -> Result<(GclRsSpan, GclRsSpan, GclRsRadixPlan), u32> {
    let image_span = elf_section(elf, b".fwimage")?;
    let sig_span = elf_section(elf, sig_section)?;
    if image_span.size == 0
        || image_span.size > GCL_RS_FW_MAX_GSP_IMAGE
        || sig_span.size != GCL_RS_FW_SIG_SPAN_SIZE
    {
        return Err(GCL_RS_FW_ERR_EINVAL);
    }
    let radix = radix_plan(image_span.size)?;
    Ok((image_span, sig_span, radix))
}

/* ================================ C FFI Exports ================================ */

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_fw_fuse_version(raw: u32) -> u32 {
    fuse_version(raw)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_fw_booter_patch(
    image: *mut u8,
    image_size: u32,
    hdr: *const GclRsBooterHdr,
    signatures: *const u8,
    sig_bytes: u32,
    fuse_ver: u32,
) -> u32 {
    if image.is_null() || hdr.is_null() || signatures.is_null() {
        return GCL_RS_FW_ERR_EINVAL;
    }
    // SAFETY: Non-null checked above; caller provides valid buffers for `image_size` / `sig_bytes`.
    let hdr_val = unsafe { *hdr };
    let img_slice = unsafe { slice::from_raw_parts_mut(image, image_size as usize) };
    let sig_slice = unsafe { slice::from_raw_parts(signatures, sig_bytes as usize) };
    match booter_patch(img_slice, &hdr_val, sig_slice, fuse_ver) {
        Ok(()) => GCL_RS_FW_OK,
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_fw_elf_section(
    elf: *const u8,
    length: usize,
    name: *const u8,
    name_len: usize,
    span: *mut GclRsSpan,
) -> u32 {
    if elf.is_null() || name.is_null() || span.is_null() || length < 64 {
        return GCL_RS_FW_ERR_EINVAL;
    }
    // SAFETY: Non-null checked above; caller guarantees valid slices of `length` / `name_len` bytes.
    let elf_slice = unsafe { slice::from_raw_parts(elf, length) };
    let name_slice = unsafe { slice::from_raw_parts(name, name_len) };
    match elf_section(elf_slice, name_slice) {
        Ok(res) => {
            unsafe { *span = res };
            GCL_RS_FW_OK
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_fw_radix_plan(size: u64, plan: *mut GclRsRadixPlan) -> u32 {
    if plan.is_null() {
        return GCL_RS_FW_ERR_EINVAL;
    }
    if size == 0 {
        return GCL_RS_FW_ERR_EINVAL;
    }
    let page_mask = (GCL_RS_FW_RADIX_PAGE as u64) - 1;
    if size > u64::MAX - page_mask {
        return GCL_RS_FW_ERR_EOVERFLOW;
    }
    // Match C behavior: zero `*plan` before returning `-ERANGE` on overflowed root level.
    unsafe { *plan = GclRsRadixPlan::default() };
    match radix_plan(size) {
        Ok(res) => {
            unsafe { *plan = res };
            GCL_RS_FW_OK
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_fw_boot_desc_parse(
    data: *const u8,
    size: usize,
    image_size: u32,
    out: *mut GclRsBootDesc,
) -> u32 {
    if data.is_null() || out.is_null() {
        return GCL_RS_FW_ERR_EINVAL;
    }
    // SAFETY: Non-null checked above; caller guarantees `data` is valid for `size` bytes.
    let buf = unsafe { slice::from_raw_parts(data, size) };
    match boot_desc_parse(buf, image_size) {
        Ok(res) => {
            unsafe { *out = res };
            GCL_RS_FW_OK
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_fw_radix_page(
    out: *mut u8,
    out_len: usize,
    children: *const u64,
    count: usize,
) -> u32 {
    if out.is_null() || children.is_null() || out_len < GCL_RS_FW_RADIX_PAGE || count == 0 {
        return GCL_RS_FW_ERR_EINVAL;
    }
    if count > GCL_RS_FW_RADIX_PAGE / 8 {
        return GCL_RS_FW_ERR_EINVAL;
    }
    // SAFETY: Non-null and bounds checked above.
    let out_slice = unsafe { slice::from_raw_parts_mut(out, out_len) };
    let child_slice = unsafe { slice::from_raw_parts(children, count) };
    match radix_page(out_slice, child_slice) {
        Ok(()) => GCL_RS_FW_OK,
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_fw_wpr_meta_pack(
    out: *mut u8,
    out_len: usize,
    layout: *const GclRsLayoutOut,
    args: *const GclRsWprArgs,
) -> u32 {
    if out.is_null() || layout.is_null() || args.is_null() || out_len < GCL_RS_FW_WPR_META_SIZE {
        return GCL_RS_FW_ERR_EINVAL;
    }
    // SAFETY: Non-null and length checked above.
    let out_slice = unsafe { slice::from_raw_parts_mut(out, out_len) };
    let layout_ref = unsafe { &*layout };
    let args_ref = unsafe { &*args };
    match wpr_meta_pack(out_slice, layout_ref, args_ref) {
        Ok(()) => GCL_RS_FW_OK,
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_fw_dma_cmd(imem: u32, secure: u32) -> u32 {
    dma_cmd(imem != 0, secure != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_fw_validate_booter(
    data: *const u8,
    size: usize,
    expect: *const GclRsUnlockBooterExpect,
    out: *mut GclRsBooterHdr,
) -> u32 {
    if data.is_null() || expect.is_null() || out.is_null() {
        return GCL_RS_FW_ERR_EINVAL;
    }
    // SAFETY: Non-null checked above; caller guarantees `data` is valid for `size` bytes.
    let buf = unsafe { slice::from_raw_parts(data, size) };
    let expect_ref = unsafe { &*expect };
    match validate_booter(buf, expect_ref) {
        Ok(hdr) => {
            unsafe { *out = hdr };
            GCL_RS_FW_OK
        }
        Err(rc) => rc,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_fw_parse_gsp_elf(
    elf: *const u8,
    length: usize,
    sig_section: *const u8,
    sig_section_len: usize,
    image_span: *mut GclRsSpan,
    sig_span: *mut GclRsSpan,
    radix: *mut GclRsRadixPlan,
) -> u32 {
    if elf.is_null()
        || sig_section.is_null()
        || image_span.is_null()
        || sig_span.is_null()
        || radix.is_null()
        || length < 64
    {
        return GCL_RS_FW_ERR_EINVAL;
    }
    // SAFETY: Non-null and length checked above.
    let elf_slice = unsafe { slice::from_raw_parts(elf, length) };
    let sig_name = unsafe { slice::from_raw_parts(sig_section, sig_section_len) };
    match parse_gsp_elf(elf_slice, sig_name) {
        Ok((img, sig, rad)) => {
            unsafe {
                *image_span = img;
                *sig_span = sig;
                *radix = rad;
            }
            GCL_RS_FW_OK
        }
        Err(rc) => rc,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;

    fn put_u16(buf: &mut [u8], off: usize, v: u16) {
        buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }

    fn put_u32(buf: &mut [u8], off: usize, v: u32) {
        buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn put_u64(buf: &mut [u8], off: usize, v: u64) {
        buf[off..off + 8].copy_from_slice(&v.to_le_bytes());
    }

    /// Build a minimal valid ELF64 LE binary with given `(name, payload)` sections.
    fn build_elf(sections: &[(&[u8], &[u8])]) -> Vec<u8> {
        // Section 0: NULL, 1..=N: user sections, N+1: .shstrtab
        let mut strtab = Vec::new();
        strtab.push(0u8);
        let mut name_offs = Vec::new();
        for &(name, _) in sections {
            name_offs.push(strtab.len() as u32);
            strtab.extend_from_slice(name);
            strtab.push(0u8);
        }
        let shstr_name_off = strtab.len() as u32;
        strtab.extend_from_slice(b".shstrtab\0");

        let mut buf = vec![0u8; 64];
        let mut data_spans = Vec::new();
        for &(_, payload) in sections {
            let off = buf.len() as u64;
            buf.extend_from_slice(payload);
            data_spans.push((off, payload.len() as u64));
        }
        let shstr_off = buf.len() as u64;
        buf.extend_from_slice(&strtab);
        let shstr_size = strtab.len() as u64;

        let shoff = buf.len() as u64;
        let shnum = (sections.len() + 2) as u16;
        let shstrndx = (sections.len() + 1) as u16;

        // ELF64 header
        buf[0..4].copy_from_slice(b"\x7fELF");
        buf[4] = 2; // 64-bit
        buf[5] = 1; // LE
        buf[6] = 1; // EV_CURRENT
        put_u32(&mut buf, 20, 1);
        put_u64(&mut buf, 40, shoff);
        put_u16(&mut buf, 52, 64);
        put_u16(&mut buf, 58, 64);
        put_u16(&mut buf, 60, shnum);
        put_u16(&mut buf, 62, shstrndx);

        // Section 0 (null)
        buf.extend_from_slice(&[0u8; 64]);
        // User sections
        for (idx, &(off, size)) in data_spans.iter().enumerate() {
            let start = buf.len();
            buf.extend_from_slice(&[0u8; 64]);
            put_u32(&mut buf, start, name_offs[idx]);
            put_u64(&mut buf, start + 24, off);
            put_u64(&mut buf, start + 32, size);
        }
        // .shstrtab section
        let start = buf.len();
        buf.extend_from_slice(&[0u8; 64]);
        put_u32(&mut buf, start, shstr_name_off);
        put_u64(&mut buf, start + 24, shstr_off);
        put_u64(&mut buf, start + 32, shstr_size);

        buf
    }

    fn sample_booter_expect() -> GclRsUnlockBooterExpect {
        GclRsUnlockBooterExpect {
            image_size: 4096,
            num_sigs: 2,
            sig_bytes: 32,
            os_data_off: 512,
            os_data_size: 256,
            app_code_size: 1024,
            patch_loc: 64,
            ucode_id: 7,
        }
    }

    fn build_booter_blob(expect: &GclRsUnlockBooterExpect) -> Vec<u8> {
        let total = 72 + expect.image_size as usize + expect.sig_bytes as usize;
        let mut buf = vec![0u8; total];
        put_u32(&mut buf, 0, GCL_RS_FW_BOOTER_MAGIC);
        put_u32(&mut buf, 4, 1);
        put_u32(&mut buf, 8, 0); // os_code_off
        put_u32(&mut buf, 12, 256); // os_code_size
        put_u32(&mut buf, 16, expect.os_data_off);
        put_u32(&mut buf, 20, expect.os_data_size);
        put_u32(&mut buf, 24, 1); // num_apps
        put_u32(&mut buf, 28, 256); // app_code_off
        put_u32(&mut buf, 32, expect.app_code_size);
        put_u32(&mut buf, 36, 256); // app_data_off
        put_u32(&mut buf, 40, 0); // app_data_size
        put_u32(&mut buf, 44, expect.patch_loc);
        put_u32(&mut buf, 48, expect.ucode_id);
        put_u32(&mut buf, 52, 1); // engine_id
        put_u32(&mut buf, 56, expect.num_sigs);
        put_u32(&mut buf, 60, expect.sig_bytes);
        put_u32(&mut buf, 64, expect.image_size);
        put_u32(&mut buf, 68, expect.sig_bytes);
        buf
    }

    #[test]
    fn fuse_version_edge_cases() {
        assert_eq!(gcl_rs_fw_fuse_version(0), 0);
        assert_eq!(gcl_rs_fw_fuse_version(0xffff_0000), 0);
        assert_eq!(gcl_rs_fw_fuse_version(1), 1);
        assert_eq!(gcl_rs_fw_fuse_version(2), 2);
        assert_eq!(gcl_rs_fw_fuse_version(3), 2);
        assert_eq!(gcl_rs_fw_fuse_version(0x000f), 4);
        assert_eq!(gcl_rs_fw_fuse_version(0x8000), 16);
        assert_eq!(gcl_rs_fw_fuse_version(0xffff_ffff), 16);
    }

    #[test]
    fn booter_patch_valid_and_errors() {
        let mut hdr = GclRsBooterHdr {
            num_apps: 1,
            num_sigs: 2,
            sig_bytes: 16,
            patch_loc: 8,
            ..GclRsBooterHdr::default()
        };
        let sigs: [u8; 16] = [
            0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, // index 0 (fuse_ver = 1)
            0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, // index 1 (fuse_ver = 0)
        ];
        let mut img = [0u8; 32];
        assert_eq!(booter_patch(&mut img, &hdr, &sigs, 0), Ok(()));
        assert_eq!(&img[8..16], &sigs[8..16]);

        assert_eq!(booter_patch(&mut img, &hdr, &sigs, 1), Ok(()));
        assert_eq!(&img[8..16], &sigs[0..8]);

        // Out of range fuse version
        assert_eq!(
            booter_patch(&mut img, &hdr, &sigs, 2),
            Err(GCL_RS_FW_ERR_ERANGE)
        );

        // Single signature ignores fuse_ver
        hdr.num_sigs = 1;
        assert_eq!(booter_patch(&mut img, &hdr, &sigs, 99), Ok(()));
        assert_eq!(&img[8..24], &sigs[0..16]);

        // Bad patch_loc / overflow
        hdr.patch_loc = 24;
        assert_eq!(
            booter_patch(&mut img, &hdr, &sigs, 0),
            Err(GCL_RS_FW_ERR_EINVAL)
        );

        // Bad num_apps / sig_bytes mismatch
        hdr.patch_loc = 0;
        hdr.num_apps = 2;
        assert_eq!(
            booter_patch(&mut img, &hdr, &sigs, 0),
            Err(GCL_RS_FW_ERR_EINVAL)
        );
        hdr.num_apps = 1;
        hdr.sig_bytes = 12;
        assert_eq!(
            booter_patch(&mut img, &hdr, &sigs, 0),
            Err(GCL_RS_FW_ERR_EINVAL)
        );
    }

    #[test]
    fn elf_section_valid_missing_duplicate_and_malformed() {
        let img_data = vec![0xaau8; 8192];
        let sig_data = vec![0xbbu8; 4096];
        let elf = build_elf(&[(b".fwimage", &img_data), (b".fwsignature_ga10x", &sig_data)]);

        let span = elf_section(&elf, b".fwimage").expect(".fwimage");
        assert_eq!(span.size, 8192);
        assert_eq!(
            &elf[span.offset as usize..(span.offset + span.size) as usize],
            img_data.as_slice()
        );

        let sig = elf_section(&elf, b".fwsignature_ga10x").expect("sig");
        assert_eq!(sig.size, 4096);

        assert_eq!(elf_section(&elf, b".nonexistent"), Err(GCL_RS_FW_ERR_ENOENT));

        // Duplicate section name rejected
        let dup = build_elf(&[(b".fwimage", &img_data), (b".fwimage", &img_data)]);
        assert_eq!(elf_section(&dup, b".fwimage"), Err(GCL_RS_FW_ERR_EINVAL));

        // Corrupt magic
        let mut bad = elf.clone();
        bad[0] = 0;
        assert_eq!(elf_section(&bad, b".fwimage"), Err(GCL_RS_FW_ERR_EINVAL));

        // Truncated header
        assert_eq!(elf_section(&elf[..63], b".fwimage"), Err(GCL_RS_FW_ERR_EINVAL));

        // Unterminated shstrtab string
        let mut unterminated = elf.clone();
        let shoff = r64(&unterminated, 40).unwrap() as usize;
        let shstrndx = r16(&unterminated, 62).unwrap() as usize;
        let shstr_off = r64(&unterminated, shoff + shstrndx * 64 + 24).unwrap() as usize;
        let shstr_size = r64(&unterminated, shoff + shstrndx * 64 + 32).unwrap() as usize;
        for b in &mut unterminated[shstr_off..shstr_off + shstr_size] {
            if *b == 0 {
                *b = b'X';
            }
        }
        assert_eq!(
            elf_section(&unterminated, b".fwimage"),
            Err(GCL_RS_FW_ERR_EINVAL)
        );
    }

    #[test]
    fn radix_plan_and_page_validation() {
        let p1 = radix_plan(1).expect("1 byte");
        assert_eq!(p1.pages, [1, 1, 1, 1]);
        assert_eq!(p1.table_pages, 3);
        assert_eq!(p1.table_bytes, 3 * 4096);
        assert_eq!(p1.data_bytes, 4096);

        // 512 pages = 2 MiB -> [1, 1, 1, 512]
        let p2m = radix_plan(2 << 20).expect("2 MiB");
        assert_eq!(p2m.pages, [1, 1, 1, 512]);
        assert_eq!(p2m.table_pages, 3);

        // 513 pages -> [1, 1, 2, 513]
        let p_plus = radix_plan((2 << 20) + 1).expect("2 MiB + 1");
        assert_eq!(p_plus.pages, [1, 1, 2, 513]);
        assert_eq!(p_plus.table_pages, 4);

        // Errors
        assert_eq!(radix_plan(0), Err(GCL_RS_FW_ERR_EINVAL));
        assert_eq!(radix_plan(u64::MAX), Err(GCL_RS_FW_ERR_EOVERFLOW));
        // Exceeds 512^3 * 4 KiB = 512 GiB -> pages[0] > 1 -> ERANGE
        assert_eq!(
            radix_plan((512u64 << 30) + 4096),
            Err(GCL_RS_FW_ERR_ERANGE)
        );

        // Radix page packing
        let mut page = [0xffu8; GCL_RS_FW_RADIX_PAGE];
        let children = [0x1000u64, 0x2000, 0x1_0000_0000];
        assert_eq!(radix_page(&mut page, &children), Ok(()));
        assert_eq!(r64(&page, 0), Some(0x1000));
        assert_eq!(r64(&page, 8), Some(0x2000));
        assert_eq!(r64(&page, 16), Some(0x1_0000_0000));
        assert_eq!(r64(&page, 24), Some(0));

        // Unaligned child rejected without touching buffer
        let mut untouched = [0x55u8; GCL_RS_FW_RADIX_PAGE];
        assert_eq!(
            radix_page(&mut untouched, &[0x1000, 0x1001]),
            Err(GCL_RS_FW_ERR_EINVAL)
        );
        assert_eq!(untouched[0], 0x55);

        // Empty or >512 children rejected
        assert_eq!(radix_page(&mut page, &[]), Err(GCL_RS_FW_ERR_EINVAL));
        let too_many = [0x1000u64; 513];
        assert_eq!(radix_page(&mut page, &too_many), Err(GCL_RS_FW_ERR_EINVAL));
    }

    #[test]
    fn boot_desc_parse_v4_and_v5() {
        // Valid v4 (GA100)
        let mut v4 = [0u8; 76];
        put_u32(&mut v4, 0, 4);
        put_u32(&mut v4, 4, 0);
        put_u32(&mut v4, 8, 1160);
        put_u32(&mut v4, 12, 1160);
        put_u32(&mut v4, 16, 16);
        let d4 = boot_desc_parse(&v4, 4096).expect("v4");
        assert_eq!(
            d4,
            GclRsBootDesc {
                code_offset: 0,
                data_offset: 1160,
                manifest_offset: 0,
                image_size: 4096,
            }
        );

        // Corrupt reserved v4 word
        let mut v4_bad = v4;
        put_u32(&mut v4_bad, 20, 1);
        assert_eq!(boot_desc_parse(&v4_bad, 4096), Err(GCL_RS_FW_ERR_EINVAL));

        // Valid v5
        let mut v5 = [0u8; 84];
        put_u32(&mut v5, 0, 5);
        // ranges: (1,2), (3,4), (8,9), (10,11), (12,13)
        put_u32(&mut v5, 4, 0);
        put_u32(&mut v5, 8, 256);
        put_u32(&mut v5, 12, 256);
        put_u32(&mut v5, 16, 256);
        put_u32(&mut v5, 32, 512); // manifest_offset
        put_u32(&mut v5, 36, 128);
        put_u32(&mut v5, 40, 1024); // data_offset
        put_u32(&mut v5, 44, 512);
        put_u32(&mut v5, 48, 2048); // code_offset
        put_u32(&mut v5, 52, 1024);
        put_u32(&mut v5, 56, 1);
        put_u32(&mut v5, 76, 4096);
        let d5 = boot_desc_parse(&v5, 4096).expect("v5");
        assert_eq!(
            d5,
            GclRsBootDesc {
                code_offset: 2048,
                data_offset: 1024,
                manifest_offset: 512,
                image_size: 4096,
            }
        );

        // Range exceeds image_size -> ERANGE
        let mut v5_range = v5;
        put_u32(&mut v5_range, 52, 3000);
        assert_eq!(boot_desc_parse(&v5_range, 4096), Err(GCL_RS_FW_ERR_ERANGE));

        // Unsupported secure partition / ITCM / SMP word -> EOPNOTSUPP
        let mut v5_unsup = v5;
        put_u32(&mut v5_unsup, 24, 1);
        assert_eq!(
            boot_desc_parse(&v5_unsup, 4096),
            Err(GCL_RS_FW_ERR_EOPNOTSUPP)
        );
        let mut v5_smp = v5;
        put_u32(&mut v5_smp, 60, 1);
        assert_eq!(
            boot_desc_parse(&v5_smp, 4096),
            Err(GCL_RS_FW_ERR_EOPNOTSUPP)
        );
    }

    #[test]
    fn wpr_meta_pack_and_dma_cmd() {
        let layout = GclRsLayoutOut {
            reserved_top: 0x1_0000_0000,
            wpr_end: 0x0_ff00_0000,
            frts_offset: 0x0_fef0_0000,
            boot_offset: 0x0_fee0_0000,
            gsp_offset: 0x0_fc00_0000,
            heap_offset: 0x0_f800_0000,
            heap_size: 0x0_0400_0000,
            wpr_start: 0x0_f700_0000,
            nonwpr_start: 0x0_f600_0000,
        };
        let args = GclRsWprArgs {
            fb_size: 0x1_0000_0000,
            vga_offset: 0x0_ff80_0000,
            frts_size: 0x0_0010_0000,
            signature_dma: 0x2000_0000,
            signature_size: 4096,
            radix_dma: 0x1000_0000,
            image_size: 0x0_0200_0000,
            boot_dma: 0x3000_0000,
            boot: GclRsBootDesc {
                code_offset: 0x100,
                data_offset: 0x200,
                manifest_offset: 0x300,
                image_size: 0x1000,
            },
        };
        let mut out = [0xffu8; GCL_RS_FW_WPR_META_SIZE];
        assert_eq!(wpr_meta_pack(&mut out, &layout, &args), Ok(()));
        assert_eq!(r64(&out, 0), Some(GCL_RS_FW_WPR_META_MAGIC));
        assert_eq!(r64(&out, 8), Some(1));
        assert_eq!(r64(&out, 16), Some(args.radix_dma));
        assert_eq!(r64(&out, 104), Some(layout.wpr_start - layout.nonwpr_start));
        assert_eq!(r64(&out, 192), Some(args.fb_size - args.vga_offset));
        assert_eq!(r64(&out, 200), Some(0));

        // Unaligned radix_dma rejected
        let mut bad_args = args;
        bad_args.radix_dma |= 1;
        assert_eq!(
            wpr_meta_pack(&mut out, &layout, &bad_args),
            Err(GCL_RS_FW_ERR_EINVAL)
        );

        // DMA command bits
        assert_eq!(gcl_rs_fw_dma_cmd(0, 0), 0x600);
        assert_eq!(gcl_rs_fw_dma_cmd(0, 1), 0x600);
        assert_eq!(gcl_rs_fw_dma_cmd(1, 0), 0x610);
        assert_eq!(gcl_rs_fw_dma_cmd(1, 1), 0x614);
    }

    #[test]
    fn validate_booter_and_parse_gsp_elf() {
        let expect = sample_booter_expect();
        let blob = build_booter_blob(&expect);
        let hdr = validate_booter(&blob, &expect).expect("valid booter");
        assert_eq!(hdr.ucode_id, expect.ucode_id);
        assert_eq!(hdr.patch_loc, expect.patch_loc);
        assert_eq!(hdr.sig_bytes, expect.sig_bytes);

        // Bad magic
        let mut bad_magic = blob.clone();
        put_u32(&mut bad_magic, 0, 0xdead_beef);
        assert_eq!(
            validate_booter(&bad_magic, &expect),
            Err(GCL_RS_FW_ERR_EINVAL)
        );

        // Wrong length
        assert_eq!(
            validate_booter(&blob[..blob.len() - 1], &expect),
            Err(GCL_RS_FW_ERR_EINVAL)
        );

        // Mismatched geometry
        let mut bad_expect = expect;
        bad_expect.patch_loc += 4;
        assert_eq!(
            validate_booter(&blob, &bad_expect),
            Err(GCL_RS_FW_ERR_EINVAL)
        );

        // Valid GSP ELF bundle
        let gsp = build_elf(&[
            (b".fwimage", &vec![0x11u8; 16384]),
            (b".fwsignature_ga10x", &vec![0x22u8; 4096]),
        ]);
        let (img, sig, rad) = parse_gsp_elf(&gsp, b".fwsignature_ga10x").expect("valid gsp");
        assert_eq!(img.size, 16384);
        assert_eq!(sig.size, 4096);
        assert_eq!(rad.pages, [1, 1, 1, 4]);

        // Wrong signature section size -> EINVAL
        let bad_sig = build_elf(&[
            (b".fwimage", &vec![0x11u8; 16384]),
            (b".fwsignature_ga10x", &vec![0x22u8; 2048]),
        ]);
        assert_eq!(
            parse_gsp_elf(&bad_sig, b".fwsignature_ga10x"),
            Err(GCL_RS_FW_ERR_EINVAL)
        );
    }

    #[test]
    fn ffi_null_pointer_guards() {
        let mut span = GclRsSpan::default();
        let mut sig_span = GclRsSpan::default();
        let mut plan = GclRsRadixPlan::default();
        let mut desc = GclRsBootDesc::default();
        let mut hdr = GclRsBooterHdr::default();
        let mut page = [0u8; GCL_RS_FW_RADIX_PAGE];
        let mut meta = [0u8; GCL_RS_FW_WPR_META_SIZE];
        let expect = sample_booter_expect();
        let layout = GclRsLayoutOut::default();
        let args = GclRsWprArgs::default();

        assert_eq!(
            gcl_rs_fw_booter_patch(ptr::null_mut(), 0, &hdr, ptr::null(), 0, 0),
            GCL_RS_FW_ERR_EINVAL
        );
        assert_eq!(
            gcl_rs_fw_elf_section(ptr::null(), 64, b".fwimage".as_ptr(), 8, &mut span),
            GCL_RS_FW_ERR_EINVAL
        );
        assert_eq!(
            gcl_rs_fw_radix_plan(4096, ptr::null_mut()),
            GCL_RS_FW_ERR_EINVAL
        );
        assert_eq!(
            gcl_rs_fw_boot_desc_parse(ptr::null(), 84, 4096, &mut desc),
            GCL_RS_FW_ERR_EINVAL
        );
        assert_eq!(
            gcl_rs_fw_radix_page(ptr::null_mut(), page.len(), ptr::null(), 1),
            GCL_RS_FW_ERR_EINVAL
        );
        assert_eq!(
            gcl_rs_fw_wpr_meta_pack(ptr::null_mut(), meta.len(), &layout, &args),
            GCL_RS_FW_ERR_EINVAL
        );
        assert_eq!(
            gcl_rs_fw_validate_booter(ptr::null(), 72, &expect, &mut hdr),
            GCL_RS_FW_ERR_EINVAL
        );
        assert_eq!(
            gcl_rs_fw_parse_gsp_elf(
                ptr::null(),
                64,
                b".sig".as_ptr(),
                4,
                &mut span,
                &mut sig_span,
                &mut plan
            ),
            GCL_RS_FW_ERR_EINVAL
        );
        // Zero-length / short output buffer guards
        assert_eq!(
            gcl_rs_fw_radix_page(page.as_mut_ptr(), 64, [0x1000u64].as_ptr(), 1),
            GCL_RS_FW_ERR_EINVAL
        );
        assert_eq!(
            gcl_rs_fw_wpr_meta_pack(meta.as_mut_ptr(), 64, &layout, &args),
            GCL_RS_FW_ERR_EINVAL
        );
    }
}
