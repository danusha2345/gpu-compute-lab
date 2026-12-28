// SPDX-License-Identifier: GPL-2.0-only
//! Pure, panic-free `#![no_std]` hardware packet and descriptor builders for
//! `gcl_kmdf.sys` and host tests.
//!
//! Covers:
//! - C46F/C56F GPFIFO entry encoding, ring push, and PRAMIN 1 MiB window math
//! - Pushbuffer method header encoding (INC / NON_INC / ONE_INC / IMMD) and
//!   media-channel pushbuffer assembly
//! - CE2 DMA copy pushbuffer builder (64-bit src/dst VA, pitch, line length,
//!   launch flags, optional host C56F semaphore release), doorbell calibration
//!   tokens, and SM copy U4 launch parameter packing
//! - GR0 QMD v2.2 / v3.0 / v4.0 field packing and patching helpers (CTA raster
//!   dims, shared memory, register count, constant buffer bindings, release
//!   semaphores, and `qmd5` cache-invalidate flag selection)
//! - GSP-RM R535.113.01 RPC message header, page-aligned queue framing, and
//!   32-bit LE XOR checksum helpers
//!
//! All slice accesses use `.get()` / `.get_mut()` exclusively so freestanding
//! `rustc --cfg gcl_hardware` emits zero `panic_bounds_check` references.

use crate::qmd_v3::{
    calc_smem_target_cfg, max_smem_bytes_for_boot0, smem_cfg_for_bytes, unpack_regs,
};

/// C56F / C7C0 / C7B5 subchannel indices.
pub const SUBCH_HOST: u32 = 0;
#[allow(dead_code)]
pub const SUBCH_COMPUTE: u32 = 1;
pub const SUBCH_COPY: u32 = 4;

/// Pushbuffer method header opcodes (bits `[31:29]`).
pub const PB_OP_INC: u32 = 1;
pub const PB_OP_NON_INC: u32 = 2;
#[allow(dead_code)]
pub const PB_OP_ONE_INC: u32 = 3;
pub const PB_OP_IMMD: u32 = 4;

/// GPFIFO entry flag: wait for previous work before fetching (`GP_ENTRY1_SYNC`).
pub const GPFIFO_FLAG_WAIT: u32 = 1;

/// QMD version selectors for `gcl_rs_pkt_qmd_*` helpers.
pub const QMD_VER_2_2: u32 = 2;
pub const QMD_VER_3_0: u32 = 3;
pub const QMD_VER_4_0: u32 = 4;

/// GSP-RM R535.113.01 queue element & RPC header constants (mirrors `gsp_packet.rs`).
pub const GSP_PAGE_BYTES: usize = 4096;
pub const GSP_MAX_PAGES: usize = 16;
pub const GSP_MQ_HDR_BYTES: usize = 48;
pub const GSP_RPC_HDR_BYTES: usize = 32;
pub const GSP_FRAME_HDR_BYTES: usize = GSP_MQ_HDR_BYTES + GSP_RPC_HDR_BYTES;
pub const GSP_MAX_WIRE_BYTES: usize = GSP_MAX_PAGES * GSP_PAGE_BYTES;
pub const GSP_MAX_PAYLOAD_BYTES: usize = GSP_MAX_WIRE_BYTES - GSP_FRAME_HDR_BYTES;
pub const GSP_RPC_VERSION: u32 = 0x0300_0000;
pub const GSP_RPC_SIGNATURE: u32 = 0x4350_5256; // "VRPC" LE
pub const GSP_RPC_REQUEST_RESULT: u32 = u32::MAX;

/// CE2 DMA copy descriptor passed to `gcl_rs_pkt_ce2_copy_build`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GclRsCe2CopyDesc {
    /// Copy engine class (e.g. `0xC7B5` Ampere, `0xC8B5` Hopper, `0xC9B5` Ada).
    /// Set to 0 to omit `SET_OBJECT`.
    pub copy_class: u32,
    /// `LAUNCH_DMA` method flags (e.g. `0x182` linear, `0x18a` 2D multi-line).
    pub launch_flags: u32,
    /// 64-bit source GPU VA.
    pub src_va: u64,
    /// 64-bit destination GPU VA.
    pub dst_va: u64,
    /// Bytes per line (`LINE_LENGTH_IN`). Must be > 0.
    pub line_length: u32,
    /// Number of lines (`LINE_COUNT`). 0 is treated as 1.
    pub line_count: u32,
    /// Source row pitch in bytes (`PITCH_IN`). Emitted when `src_pitch != 0 || dst_pitch != 0`.
    pub src_pitch: u32,
    /// Destination row pitch in bytes (`PITCH_OUT`). Emitted when `src_pitch != 0 || dst_pitch != 0`.
    pub dst_pitch: u32,
    /// Optional host C56F release semaphore GPU VA (0 = omit release).
    pub sem_va: u64,
    /// Release semaphore 32-bit payload.
    pub sem_payload: u32,
    /// `C56F_SEM_EXECUTE` flags (e.g. `0x0010_0001` for RELEASE | WFI_EN).
    pub sem_flags: u32,
}

const _: () = {
    assert!(core::mem::size_of::<GclRsCe2CopyDesc>() == 56);
};

#[inline]
fn set_u32(buf: &mut [u32], idx: usize, val: u32) {
    if let Some(slot) = buf.get_mut(idx) {
        *slot = val;
    }
}

#[inline]
fn get_u32(buf: &[u32], idx: usize) -> u32 {
    buf.get(idx).copied().unwrap_or(0)
}

#[inline]
fn read_le_u32(buf: &[u8], off: usize) -> Option<u32> {
    let b0 = *buf.get(off)?;
    let b1 = *buf.get(off.checked_add(1)?)?;
    let b2 = *buf.get(off.checked_add(2)?)?;
    let b3 = *buf.get(off.checked_add(3)?)?;
    Some(u32::from_le_bytes([b0, b1, b2, b3]))
}

#[inline]
fn write_le_u32(buf: &mut [u8], off: usize, val: u32) -> bool {
    let b = val.to_le_bytes();
    let Some(off3) = off.checked_add(3) else {
        return false;
    };
    if off3 >= buf.len() {
        return false;
    }
    if let Some(s) = buf.get_mut(off) {
        *s = b[0];
    }
    if let Some(s) = buf.get_mut(off + 1) {
        *s = b[1];
    }
    if let Some(s) = buf.get_mut(off + 2) {
        *s = b[2];
    }
    if let Some(s) = buf.get_mut(off + 3) {
        *s = b[3];
    }
    true
}

#[inline]
fn write_le_u64(buf: &mut [u8], off: usize, val: u64) -> bool {
    let lo = val as u32;
    let hi = (val >> 32) as u32;
    write_le_u32(buf, off, lo) && write_le_u32(buf, off + 4, hi)
}

struct PbWriter<'a> {
    buf: &'a mut [u32],
    pos: usize,
    overflow: bool,
}

impl<'a> PbWriter<'a> {
    #[inline]
    fn new(buf: &'a mut [u32]) -> Self {
        Self {
            buf,
            pos: 0,
            overflow: false,
        }
    }

    #[inline]
    fn push(&mut self, word: u32) {
        if let Some(slot) = self.buf.get_mut(self.pos) {
            *slot = word;
            self.pos += 1;
        } else {
            self.overflow = true;
        }
    }

    #[inline]
    fn finish(self) -> u32 {
        if self.overflow { 0 } else { self.pos as u32 }
    }
}

// ============================================================================
// 1. GPFIFO Entry Encoding, Ring Push & PRAMIN 1 MiB Window Math
// ============================================================================

/// Pure GPFIFO entry encoder (C46F / C56F `GP_ENTRY0 | (GP_ENTRY1 << 32)`).
///
/// Masks `va` to 40-bit 4-byte-aligned GPU VA (`bits [39:2]`), encodes `words`
/// into `bits [62:42]` (21-bit word count), and sets `GP_ENTRY1_SYNC` (`bit 63`)
/// when `(flags & GPFIFO_FLAG_WAIT) != 0`.
#[inline]
pub const fn encode_gpfifo_entry(va: u64, words: u32, flags: u32) -> u64 {
    (va & 0x0000_00ff_ffff_fffc_u64)
        | (((words as u64) & 0x1f_ffff_u64) << 42)
        | (((flags & GPFIFO_FLAG_WAIT) as u64) << 63)
}

/// FFI wrapper for `encode_gpfifo_entry`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_pkt_gpfifo_entry(va: u64, words: u32, flags: u32) -> u64 {
    encode_gpfifo_entry(va, words, flags)
}

/// Encodes one GPFIFO entry into `ring[put % ring_entries]` and returns the
/// wrapped next `put` index `(put + 1) % ring_entries`.
///
/// Returns `put` unchanged if `ring` is null or `ring_entries == 0`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_pkt_gpfifo_push(
    ring: *mut u64,
    ring_entries: u32,
    put: u32,
    va: u64,
    words: u32,
    flags: u32,
) -> u32 {
    if ring.is_null() || ring_entries == 0 {
        return put;
    }
    let idx = (put % ring_entries) as usize;
    let slice = unsafe { core::slice::from_raw_parts_mut(ring, ring_entries as usize) };
    if let Some(slot) = slice.get_mut(idx) {
        *slot = encode_gpfifo_entry(va, words, flags);
    }
    (put.wrapping_add(1)) % ring_entries
}

/// Computes the PRAMIN 1 MiB window selector (`NV_PBUS_BAR0_WINDOW`) and BAR0
/// aperture offset for a 64-bit physical address.
///
/// Returns 1 on success, 0 if either output pointer is null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_pkt_pramin_window(
    pa: u64,
    aperture_base: u32,
    out_sel: *mut u32,
    out_off: *mut u32,
) -> u32 {
    if out_sel.is_null() || out_off.is_null() {
        return 0;
    }
    const WIN_MASK: u64 = (1024 * 1024) - 1;
    let sel = ((pa & !WIN_MASK) >> 16) as u32;
    let off = aperture_base.wrapping_add((pa & WIN_MASK) as u32);
    unsafe {
        *out_sel = sel;
        *out_off = off;
    }
    1
}

// ============================================================================
// 2. Pushbuffer Method Header Encoding & Media Submit Pushbuffer
// ============================================================================

/// Encodes a 32-bit NVIDIA pushbuffer method header word:
/// `((op & 7) << 29) | ((count & 0x1fff) << 16) | ((subch & 7) << 13) | ((mthd >> 2) & 0x1fff)`.
#[inline]
pub const fn encode_pb_hdr(op: u32, subch: u32, mthd: u32, count: u32) -> u32 {
    ((op & 0x7) << 29)
        | ((count & 0x1fff) << 16)
        | ((subch & 0x7) << 13)
        | ((mthd >> 2) & 0x1fff)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_pkt_pb_hdr(op: u32, subch: u32, mthd: u32, count: u32) -> u32 {
    encode_pb_hdr(op, subch, mthd, count)
}

/// Incrementing method header (`op = 1`).
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_pkt_pb_hdr_inc(subch: u32, mthd: u32, count: u32) -> u32 {
    encode_pb_hdr(PB_OP_INC, subch, mthd, count)
}

/// Non-incrementing method header (`op = 2`):
/// `(2U << 29) | (count << 16) | (subch << 13) | (mthd >> 2)`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_pkt_pb_hdr_non_inc(subch: u32, mthd: u32, count: u32) -> u32 {
    encode_pb_hdr(PB_OP_NON_INC, subch, mthd, count)
}

/// Immediate-data method header (`op = 4`).
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_pkt_pb_hdr_immd(subch: u32, mthd: u32, data: u32) -> u32 {
    encode_pb_hdr(PB_OP_IMMD, subch, mthd, data)
}

/// Emits a 6-word C56F host `SEM_EXECUTE` packet into `w`.
#[inline]
fn emit_sem_execute(w: &mut PbWriter<'_>, sem_va: u64, payload: u32, flags: u32) {
    w.push(encode_pb_hdr(PB_OP_INC, SUBCH_HOST, 0x05c, 5));
    w.push(sem_va as u32);
    w.push((sem_va >> 32) as u32);
    w.push(payload);
    w.push(0);
    w.push(flags);
}

/// Copies `words[..word_count]` (if `word_count > 0`) into `out` and appends a
/// 6-word C56F host `SEM_EXECUTE` release packet.
///
/// Returns total words written (`word_count + 6`), or 0 on null/capacity error.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_pkt_media_submit_pb(
    out: *mut u32,
    out_cap: u32,
    words: *const u32,
    word_count: u32,
    sem_va: u64,
    tag: u32,
    sem_flags: u32,
) -> u32 {
    if out.is_null() || sem_va == 0 {
        return 0;
    }
    if word_count > 0 && words.is_null() {
        return 0;
    }
    let Some(total) = word_count.checked_add(6) else {
        return 0;
    };
    if total > out_cap {
        return 0;
    }
    let dst = unsafe { core::slice::from_raw_parts_mut(out, out_cap as usize) };
    let mut w = PbWriter::new(dst);
    if word_count > 0 {
        let src = unsafe { core::slice::from_raw_parts(words, word_count as usize) };
        let mut i = 0usize;
        while i < src.len() {
            w.push(get_u32(src, i));
            i += 1;
        }
    }
    emit_sem_execute(&mut w, sem_va, tag, sem_flags);
    w.finish()
}

// ============================================================================
// 3. CE2 DMA Copy Pushbuffer Builder, Doorbell Tokens & SM Copy U4 Params
// ============================================================================

/// Builds a standalone CE2 (C7B5/C8B5/C9B5) DMA copy pushbuffer from `desc`,
/// with optional `SET_OBJECT`, 2D pitch methods, `LAUNCH_DMA`, and optional
/// trailing C56F host `SEM_EXECUTE` release.
///
/// Returns the number of 32-bit words written, or 0 on null/invalid/overflow.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_pkt_ce2_copy_build(
    out: *mut u32,
    out_cap: u32,
    desc: *const GclRsCe2CopyDesc,
) -> u32 {
    if out.is_null() || desc.is_null() || out_cap == 0 {
        return 0;
    }
    let d = unsafe { *desc };
    if d.src_va == 0 || d.dst_va == 0 || d.line_length == 0 {
        return 0;
    }
    let lines = if d.line_count == 0 { 1 } else { d.line_count };
    let has_pitch = d.src_pitch != 0 || d.dst_pitch != 0;
    let dst = unsafe { core::slice::from_raw_parts_mut(out, out_cap as usize) };
    let mut w = PbWriter::new(dst);

    if d.copy_class != 0 {
        w.push(encode_pb_hdr(PB_OP_INC, SUBCH_COPY, 0x000, 1));
        w.push(d.copy_class);
    }
    // OFFSET_IN_UPPER (0x400), OFFSET_IN_LOWER (0x404),
    // OFFSET_OUT_UPPER (0x408), OFFSET_OUT_LOWER (0x40c)
    w.push(encode_pb_hdr(PB_OP_INC, SUBCH_COPY, 0x400, 4));
    w.push((d.src_va >> 32) as u32);
    w.push(d.src_va as u32);
    w.push((d.dst_va >> 32) as u32);
    w.push(d.dst_va as u32);

    if has_pitch {
        // PITCH_IN (0x410), PITCH_OUT (0x414), LINE_LENGTH_IN (0x418), LINE_COUNT (0x41c)
        w.push(encode_pb_hdr(PB_OP_INC, SUBCH_COPY, 0x410, 4));
        w.push(d.src_pitch);
        w.push(d.dst_pitch);
        w.push(d.line_length);
        w.push(lines);
    } else {
        // LINE_LENGTH_IN (0x418), LINE_COUNT (0x41c)
        w.push(encode_pb_hdr(PB_OP_INC, SUBCH_COPY, 0x418, 2));
        w.push(d.line_length);
        w.push(lines);
    }

    // LAUNCH_DMA (0x300)
    w.push(encode_pb_hdr(PB_OP_INC, SUBCH_COPY, 0x300, 1));
    w.push(d.launch_flags);

    if d.sem_va != 0 {
        emit_sem_execute(&mut w, d.sem_va, d.sem_payload, d.sem_flags);
    }

    w.finish()
}

/// Builds the 6 candidate doorbell tokens used for one-time CE2 doorbell
/// calibration in `GclHwCeCopyEx`.
///
/// Returns 6 on success, 0 if `out_tokens` is null or `max_tokens < 6`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_pkt_ce2_doorbell_tokens(
    runlist: u32,
    chid: u32,
    out_tokens: *mut u32,
    max_tokens: u32,
) -> u32 {
    if out_tokens.is_null() || max_tokens < 6 {
        return 0;
    }
    let ch = chid & 0xffff;
    let rl_hi = runlist << 16;
    let slice = unsafe { core::slice::from_raw_parts_mut(out_tokens, max_tokens as usize) };
    set_u32(slice, 0, rl_hi | 1);
    set_u32(slice, 1, rl_hi | ch);
    set_u32(slice, 2, rl_hi);
    set_u32(slice, 3, rl_hi | 2);
    set_u32(slice, 4, ch);
    set_u32(slice, 5, 1);
    6
}

/// Computes block count and packs the 20-byte parameter buffer
/// `[src_va: u64, dst_va: u64, n_vec: u32]` for `GclLaunchSmCopyU4`.
///
/// Returns 20 (parameter byte count) on success, 0 on null/invalid capacity.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_pkt_sm_copy_u4_params(
    src_va: u64,
    dst_va: u64,
    copy_bytes: u64,
    max_blocks: u32,
    out_blocks: *mut u32,
    out_params: *mut u8,
    params_cap: u32,
) -> u32 {
    if out_blocks.is_null() || out_params.is_null() || params_cap < 20 || max_blocks == 0 {
        return 0;
    }
    let n_vec = copy_bytes / 16;
    let mut blocks = (n_vec.saturating_add(255) / 256) as u32;
    if blocks == 0 {
        blocks = 1;
    }
    if blocks > max_blocks {
        blocks = max_blocks;
    }
    let n32 = n_vec as u32;
    let buf = unsafe { core::slice::from_raw_parts_mut(out_params, params_cap as usize) };
    if !write_le_u64(buf, 0, src_va)
        || !write_le_u64(buf, 8, dst_va)
        || !write_le_u32(buf, 16, n32)
    {
        return 0;
    }
    unsafe {
        *out_blocks = blocks;
    }
    20
}

// ============================================================================
// 4. GR0 QMD v2.2 / v3.0 / v4.0 Field Packing & Patching Helpers
// ============================================================================

#[inline]
const fn qmd_min_words(version: u32) -> usize {
    match version {
        QMD_VER_2_2 | QMD_VER_3_0 => 64,
        QMD_VER_4_0 => 128,
        _ => 0,
    }
}

#[inline]
const fn nz1(v: u32) -> u32 {
    if v == 0 { 1 } else { v }
}

/// Packs CTA grid (`gx, gy, gz`) and block (`bx, by, bz`) dimensions into a
/// QMD v2.2, v3.0, or v4.0 descriptor.
///
/// - v2.2: `qmd[12] = gx`, `qmd[13] = (gy & 0xFFFF) | ((gz & 0xFFFF) << 16)`,
///   `qmd[18] = (qmd[18] & 0xFFFF) | ((bx & 0xFFFF) << 16)`,
///   `qmd[19] = (by & 0xFFFF) | ((bz & 0xFFFF) << 16)`.
/// - v3.0 / v4.0: `qmd[12] = gx`, `qmd[13] = gy`, `qmd[14] = gz`,
///   `qmd[18] = (qmd[18] & 0xFFFF) | ((bx & 0xFFFF) << 16)`,
///   `qmd[19] = (by & 0xFFFF) | ((bz & 0xFFFF) << 16)`.
///
/// Returns 1 on success, 0 on null pointer, unsupported version, or short buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_pkt_qmd_set_cta_dims(
    qmd: *mut u32,
    qmd_words: u32,
    version: u32,
    gx: u32,
    gy: u32,
    gz: u32,
    bx: u32,
    by: u32,
    bz: u32,
) -> u32 {
    let min_w = qmd_min_words(version);
    if qmd.is_null() || min_w == 0 || (qmd_words as usize) < min_w {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(qmd, qmd_words as usize) };
    let gx = nz1(gx);
    let gy = nz1(gy);
    let gz = nz1(gz);
    let bx = nz1(bx);
    let by = nz1(by);
    let bz = nz1(bz);

    set_u32(slice, 12, gx);
    if version == QMD_VER_2_2 {
        set_u32(slice, 13, (gy & 0xffff) | ((gz & 0xffff) << 16));
    } else {
        set_u32(slice, 13, gy);
        set_u32(slice, 14, gz);
    }
    let w18 = (get_u32(slice, 18) & 0xffff) | ((bx & 0xffff) << 16);
    set_u32(slice, 18, w18);
    set_u32(slice, 19, (by & 0xffff) | ((bz & 0xffff) << 16));
    1
}

/// Packs shared memory size/carveout (`qmd[17]`), register count & target SMEM
/// config (`qmd[20]`), and barrier count (`qmd[23]`) for QMD v2.2 / v3.0 / v4.0.
///
/// Preserves existing constant-buffer valid mask in `qmd[20]` bits `[7:0]`.
/// Returns 1 on success, 0 on null/invalid version/short buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_pkt_qmd_set_resources(
    qmd: *mut u32,
    qmd_words: u32,
    version: u32,
    boot0: u32,
    shared_bytes: u32,
    regs_packed: u32,
    bx: u32,
    by: u32,
    bz: u32,
) -> u32 {
    let min_w = qmd_min_words(version);
    if qmd.is_null() || min_w == 0 || (qmd_words as usize) < min_w {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(qmd, qmd_words as usize) };
    let (regs, barriers, carve_hint) = unpack_regs(regs_packed);
    let max_smem_cfg = smem_cfg_for_bytes(max_smem_bytes_for_boot0(boot0));
    let smem_aligned = shared_bytes.saturating_add(255) & !255;
    let smem_cfg = smem_cfg_for_bytes(smem_aligned);
    let target_smem_cfg = calc_smem_target_cfg(boot0, smem_aligned, regs, bx, by, bz, carve_hint);

    set_u32(
        slice,
        17,
        (smem_aligned & 0x3_ffff) | (smem_cfg << 18) | (max_smem_cfg << 25),
    );
    let cb_mask = get_u32(slice, 20) & 0xff;
    set_u32(
        slice,
        20,
        cb_mask | ((regs & 0x1ff) << 8) | ((target_smem_cfg & 0x7f) << 17),
    );
    let w23 = (get_u32(slice, 23) & !(0x1f << 27)) | ((barriers & 0x1f) << 27);
    set_u32(slice, 23, w23);
    1
}

/// Binds or clears constant buffer `slot` (`0..=7`) in a QMD v2.2 / v3.0 / v4.0
/// descriptor, updating `qmd[32 + slot*2]`, `qmd[32 + slot*2 + 1]`, and the
/// valid bit `(1 << slot)` in `qmd[20]`.
///
/// Returns 1 on success, 0 on null/invalid version/slot/short buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_pkt_qmd_set_cb(
    qmd: *mut u32,
    qmd_words: u32,
    version: u32,
    slot: u32,
    va: u64,
    size_bytes: u32,
    valid: u32,
    invalidate: u32,
) -> u32 {
    let min_w = qmd_min_words(version);
    if qmd.is_null() || min_w == 0 || (qmd_words as usize) < min_w || slot >= 8 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(qmd, qmd_words as usize) };
    let base = 32usize + (slot as usize) * 2;
    let w20 = get_u32(slice, 20);
    if valid != 0 && va != 0 && size_bytes > 0 {
        let units = size_bytes.saturating_add(15) / 16;
        let inv = if invalidate != 0 { 1u32 << 18 } else { 0 };
        set_u32(slice, base, va as u32);
        set_u32(
            slice,
            base + 1,
            (((va >> 32) as u32) & 0x1_ffff) | inv | ((units & 0x1fff) << 19),
        );
        set_u32(slice, 20, w20 | (1u32 << slot));
    } else {
        set_u32(slice, base, 0);
        set_u32(slice, base + 1, 0);
        set_u32(slice, 20, w20 & !(1u32 << slot));
    }
    1
}

/// Configures release semaphore `slot` (`0` or `1`) in a QMD v2.2 / v3.0 / v4.0
/// descriptor (`qmd[24..27]` for slot 0, `qmd[28..31]` for slot 1).
///
/// Returns 1 on success, 0 on null/invalid version/slot/short buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_pkt_qmd_set_release_sem(
    qmd: *mut u32,
    qmd_words: u32,
    version: u32,
    slot: u32,
    sem_va: u64,
    payload: u32,
    enable: u32,
    wfi: u32,
) -> u32 {
    let min_w = qmd_min_words(version);
    if qmd.is_null() || min_w == 0 || (qmd_words as usize) < min_w || slot >= 2 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(qmd, qmd_words as usize) };
    let base = if slot == 0 { 24usize } else { 28usize };
    if enable != 0 && sem_va != 0 {
        let wfi_bit = if wfi != 0 { 1u32 << 19 } else { 0 };
        set_u32(slice, base, sem_va as u32);
        set_u32(
            slice,
            base + 1,
            (((sem_va >> 32) as u32) & 0x1_ffff) | wfi_bit | (1u32 << 23) | (1u32 << 30),
        );
        set_u32(slice, base + 2, payload);
    } else {
        set_u32(slice, base, 0);
        set_u32(slice, base + 1, 0);
        set_u32(slice, base + 2, 0);
    }
    1
}

/// Computes `qmd[5]` cache-invalidation mask for `GclExecutePendingKernel`.
///
/// Matches the exact `gcl_hw.c` policy:
/// - `is_first != 0 && data_dirty != 0` => `0x3f << 26`
/// - `use_meta != 0` => `0x28 << 26`
/// - `code_changed != 0` => `0x3f << 26`
/// - otherwise => `0`
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_pkt_qmd_select_qmd5(
    is_first: u32,
    data_dirty: u32,
    use_meta: u32,
    code_changed: u32,
) -> u32 {
    if is_first != 0 && data_dirty != 0 {
        0x3fu32 << 26
    } else if use_meta != 0 {
        0x28u32 << 26
    } else if code_changed != 0 {
        0x3fu32 << 26
    } else {
        0
    }
}

// ============================================================================
// 5. GSP-RM R535.113.01 RPC Header, Framing & 32-bit LE XOR Checksum Helpers
// ============================================================================

/// Pure 32-bit LE XOR checksum matching `gsp_packet::xor` and Nouveau's folded
/// 64-bit XOR (`r535_gsp_cmdq_push`). Trailing 1..3 bytes are zero-padded.
pub fn gsp_xor_checksum(data: &[u8]) -> u32 {
    let mut sum = 0u32;
    let mut off = 0usize;
    while off + 4 <= data.len() {
        let b0 = data.get(off).copied().unwrap_or(0);
        let b1 = data.get(off + 1).copied().unwrap_or(0);
        let b2 = data.get(off + 2).copied().unwrap_or(0);
        let b3 = data.get(off + 3).copied().unwrap_or(0);
        sum ^= u32::from_le_bytes([b0, b1, b2, b3]);
        off += 4;
    }
    if off < data.len() {
        let mut tail = [0u8; 4];
        let mut k = 0usize;
        while off + k < data.len() && k < 4 {
            if let Some(dst) = tail.get_mut(k) {
                *dst = data.get(off + k).copied().unwrap_or(0);
            }
            k += 1;
        }
        sum ^= u32::from_le_bytes(tail);
    }
    sum
}

/// FFI wrapper for `gsp_xor_checksum`. Returns 0 if `data` is null or `len == 0`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_pkt_gsp_checksum(data: *const u8, len: usize) -> u32 {
    if data.is_null() || len == 0 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts(data, len) };
    gsp_xor_checksum(slice)
}

/// Packs a 32-byte GSP-RM `rpc_message_header_v` into `out[0..32]`.
///
/// Returns 32 on success, 0 if `out` is null, `out_len < 32`, or `payload_len`
/// overflows `32 + payload_len`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_pkt_gsp_rpc_hdr_pack(
    out: *mut u8,
    out_len: usize,
    func: u32,
    payload_len: u32,
    result: u32,
    rpc_seq: u32,
) -> u32 {
    if out.is_null() || out_len < GSP_RPC_HDR_BYTES {
        return 0;
    }
    let Some(rpc_len) = payload_len.checked_add(GSP_RPC_HDR_BYTES as u32) else {
        return 0;
    };
    let slice = unsafe { core::slice::from_raw_parts_mut(out, out_len) };
    let private_res = if result == GSP_RPC_REQUEST_RESULT {
        GSP_RPC_REQUEST_RESULT
    } else {
        0
    };
    if !write_le_u32(slice, 0, GSP_RPC_VERSION)
        || !write_le_u32(slice, 4, GSP_RPC_SIGNATURE)
        || !write_le_u32(slice, 8, rpc_len)
        || !write_le_u32(slice, 12, func)
        || !write_le_u32(slice, 16, result)
        || !write_le_u32(slice, 20, private_res)
        || !write_le_u32(slice, 24, rpc_seq)
        || !write_le_u32(slice, 28, 0)
    {
        return 0;
    }
    GSP_RPC_HDR_BYTES as u32
}

/// Computes the page-aligned wire length for a GSP-RM queue message with
/// `payload_len` payload bytes, or 0 if `payload_len > GSP_MAX_PAYLOAD_BYTES`.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_pkt_gsp_frame_wire_len(payload_len: usize) -> usize {
    if payload_len > GSP_MAX_PAYLOAD_BYTES {
        return 0;
    }
    (GSP_FRAME_HDR_BYTES + payload_len).div_ceil(GSP_PAGE_BYTES) * GSP_PAGE_BYTES
}

/// Packs a complete page-aligned R535.113.01 `GSP_MSG_QUEUE_ELEMENT` (48-byte
/// MQ header + 32-byte RPC header + payload + zero padding + XOR checksum).
///
/// Returns total wire bytes written (multiple of 4096) on success, or 0 on
/// invalid arguments / insufficient buffer capacity.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_pkt_gsp_msg_frame_pack(
    out: *mut u8,
    out_len: usize,
    mq_seq: u32,
    func: u32,
    rpc_seq: u32,
    result: u32,
    payload: *const u8,
    payload_len: usize,
) -> u32 {
    if out.is_null() || (payload_len > 0 && payload.is_null()) {
        return 0;
    }
    let wire_len = gcl_rs_pkt_gsp_frame_wire_len(payload_len);
    if wire_len == 0 || out_len < wire_len {
        return 0;
    }
    let dst = unsafe { core::slice::from_raw_parts_mut(out, wire_len) };
    let mut i = 0usize;
    while i < wire_len {
        if let Some(b) = dst.get_mut(i) {
            *b = 0;
        }
        i += 1;
    }

    let pages = (wire_len / GSP_PAGE_BYTES) as u32;
    let private_res = if result == GSP_RPC_REQUEST_RESULT {
        GSP_RPC_REQUEST_RESULT
    } else {
        0
    };
    let rpc_len = (GSP_RPC_HDR_BYTES + payload_len) as u32;

    if !write_le_u32(dst, 36, mq_seq)
        || !write_le_u32(dst, 40, pages)
        || !write_le_u32(dst, 48, GSP_RPC_VERSION)
        || !write_le_u32(dst, 52, GSP_RPC_SIGNATURE)
        || !write_le_u32(dst, 56, rpc_len)
        || !write_le_u32(dst, 60, func)
        || !write_le_u32(dst, 64, result)
        || !write_le_u32(dst, 68, private_res)
        || !write_le_u32(dst, 72, rpc_seq)
    {
        return 0;
    }

    if payload_len > 0 {
        let src = unsafe { core::slice::from_raw_parts(payload, payload_len) };
        let mut k = 0usize;
        while k < payload_len {
            if let Some(slot) = dst.get_mut(GSP_FRAME_HDR_BYTES + k) {
                *slot = src.get(k).copied().unwrap_or(0);
            }
            k += 1;
        }
    }

    let chk = gsp_xor_checksum(dst);
    if !write_le_u32(dst, 32, chk) {
        return 0;
    }
    wire_len as u32
}

/// Validates a complete page-aligned R535.113.01 `GSP_MSG_QUEUE_ELEMENT`:
/// checks size, `elemCount`, `GSP_RPC_VERSION`, `"VRPC"` signature, and
/// `gsp_xor_checksum(frame) == 0`.
///
/// Writes `function`, `payload_len`, and `rpc_result` to any non-null output
/// pointers. Returns 1 if valid, 0 if invalid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_pkt_gsp_msg_frame_verify(
    frame: *const u8,
    frame_len: usize,
    out_func: *mut u32,
    out_payload_len: *mut u32,
    out_rpc_result: *mut u32,
) -> u32 {
    if frame.is_null() || frame_len < GSP_PAGE_BYTES || (frame_len % GSP_PAGE_BYTES) != 0 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts(frame, frame_len) };
    let (Some(pages), Some(ver), Some(sig), Some(rpc_len), Some(func), Some(res)) = (
        read_le_u32(slice, 40),
        read_le_u32(slice, 48),
        read_le_u32(slice, 52),
        read_le_u32(slice, 56),
        read_le_u32(slice, 60),
        read_le_u32(slice, 64),
    ) else {
        return 0;
    };
    if ver != GSP_RPC_VERSION || sig != GSP_RPC_SIGNATURE {
        return 0;
    }
    let Some(payload_len) = (rpc_len as usize).checked_sub(GSP_RPC_HDR_BYTES) else {
        return 0;
    };
    let expected_wire = gcl_rs_pkt_gsp_frame_wire_len(payload_len);
    if expected_wire == 0 || expected_wire != frame_len || pages as usize != frame_len / GSP_PAGE_BYTES
    {
        return 0;
    }
    if gsp_xor_checksum(slice) != 0 {
        return 0;
    }
    if !out_func.is_null() {
        unsafe { *out_func = func };
    }
    if !out_payload_len.is_null() {
        unsafe { *out_payload_len = payload_len as u32 };
    }
    if !out_rpc_result.is_null() {
        unsafe { *out_rpc_result = res };
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;

    #[test]
    fn gpfifo_entry_and_ring_push_exact_bits() {
        let va = 0x80_4040_0000_u64 + 208 * 4096;
        let e = gcl_rs_pkt_gpfifo_entry(va, 12, 0);
        assert_eq!(e, va | (12u64 << 42));

        let e_wait = gcl_rs_pkt_gpfifo_entry(va | 3, 0x1f_ffff, GPFIFO_FLAG_WAIT);
        assert_eq!(e_wait, (va & !3) | (0x1f_ffff_u64 << 42) | (1u64 << 63));

        // Upper bits >= 40 in VA are masked off cleanly.
        let e_hi = gcl_rs_pkt_gpfifo_entry(0xffff_ffff_8040_4000, 6, 0);
        assert_eq!(e_hi, 0x0000_00ff_8040_4000 | (6u64 << 42));

        let mut ring = [0u64; 4];
        let next = unsafe { gcl_rs_pkt_gpfifo_push(ring.as_mut_ptr(), 4, 3, va, 6, 0) };
        assert_eq!(next, 0);
        assert_eq!(ring[3], va | (6u64 << 42));
        assert_eq!(ring[0], 0);

        // Null / zero-length guards.
        assert_eq!(
            unsafe { gcl_rs_pkt_gpfifo_push(ptr::null_mut(), 4, 2, va, 6, 0) },
            2
        );
        assert_eq!(
            unsafe { gcl_rs_pkt_gpfifo_push(ring.as_mut_ptr(), 0, 2, va, 6, 0) },
            2
        );
    }

    #[test]
    fn pramin_window_calculation_and_null_guards() {
        let mut sel = 0u32;
        let mut off = 0u32;
        let pa = 0x0000_0001_2345_6780_u64;
        assert_eq!(
            unsafe { gcl_rs_pkt_pramin_window(pa, 0x70_0000, &mut sel, &mut off) },
            1
        );
        assert_eq!(sel, ((pa & !(1048576u64 - 1)) >> 16) as u32);
        assert_eq!(off, 0x70_0000 + (pa & (1048576u64 - 1)) as u32);

        assert_eq!(
            unsafe { gcl_rs_pkt_pramin_window(pa, 0x70_0000, ptr::null_mut(), &mut off) },
            0
        );
        assert_eq!(
            unsafe { gcl_rs_pkt_pramin_window(pa, 0x70_0000, &mut sel, ptr::null_mut()) },
            0
        );
    }

    #[test]
    fn pushbuffer_headers_and_media_submit_pb() {
        assert_eq!(
            gcl_rs_pkt_pb_hdr_non_inc(SUBCH_COMPUTE, 0x02bc, 4),
            (2u32 << 29) | (4u32 << 16) | (SUBCH_COMPUTE << 13) | (0x02bc >> 2)
        );
        assert_eq!(
            gcl_rs_pkt_pb_hdr_inc(SUBCH_HOST, 0x05c, 5),
            (1u32 << 29) | (5u32 << 16) | (0x05c >> 2)
        );
        assert_eq!(
            gcl_rs_pkt_pb_hdr_immd(SUBCH_COPY, 0x300, 0x182),
            (4u32 << 29) | (0x182u32 << 16) | (SUBCH_COPY << 13) | (0x300 >> 2)
        );
        assert_eq!(
            gcl_rs_pkt_pb_hdr(PB_OP_ONE_INC, SUBCH_COMPUTE, 0x02bc, 8),
            (3u32 << 29) | (8u32 << 16) | (SUBCH_COMPUTE << 13) | (0x02bc >> 2)
        );

        let user_words = [0x2001_0000u32, 0xc7b0u32];
        let mut pb = [0u32; 16];
        let sem_va = 0x80_4040_c3c0_u64;
        let nw = unsafe {
            gcl_rs_pkt_media_submit_pb(
                pb.as_mut_ptr(),
                16,
                user_words.as_ptr(),
                2,
                sem_va,
                42,
                0x0010_0001,
            )
        };
        assert_eq!(nw, 8);
        assert_eq!(pb[0], 0x2001_0000);
        assert_eq!(pb[1], 0xc7b0);
        assert_eq!(pb[2], gcl_rs_pkt_pb_hdr_inc(SUBCH_HOST, 0x05c, 5));
        assert_eq!(pb[3], sem_va as u32);
        assert_eq!(pb[4], (sem_va >> 32) as u32);
        assert_eq!(pb[5], 42);
        assert_eq!(pb[6], 0);
        assert_eq!(pb[7], 0x0010_0001);

        // Zero user words (ping-only) succeeds with 6 words.
        let nw_ping = unsafe {
            gcl_rs_pkt_media_submit_pb(pb.as_mut_ptr(), 6, ptr::null(), 0, sem_va, 7, 0x0010_0001)
        };
        assert_eq!(nw_ping, 6);

        // Capacity / null guards.
        assert_eq!(
            unsafe {
                gcl_rs_pkt_media_submit_pb(pb.as_mut_ptr(), 7, user_words.as_ptr(), 2, sem_va, 1, 1)
            },
            0
        );
        assert_eq!(
            unsafe {
                gcl_rs_pkt_media_submit_pb(pb.as_mut_ptr(), 16, ptr::null(), 2, sem_va, 1, 1)
            },
            0
        );
        assert_eq!(
            unsafe {
                gcl_rs_pkt_media_submit_pb(ptr::null_mut(), 16, user_words.as_ptr(), 2, sem_va, 1, 1)
            },
            0
        );
    }

    #[test]
    fn ce2_copy_builder_linear_and_2d_and_guards() {
        let mut pb = [0u32; 32];
        let desc = GclRsCe2CopyDesc {
            copy_class: 0xc7b5,
            launch_flags: 0x182,
            src_va: 0x80_5000_1000,
            dst_va: 0x80_6000_2000,
            line_length: 4096,
            line_count: 1,
            src_pitch: 0,
            dst_pitch: 0,
            sem_va: 0x80_4040_c380,
            sem_payload: 99,
            sem_flags: 0x0010_0001,
        };
        let nw = unsafe { gcl_rs_pkt_ce2_copy_build(pb.as_mut_ptr(), 32, &desc) };
        // 2 (SET_OBJECT) + 5 (OFFSETS) + 3 (LEN/CNT) + 2 (LAUNCH) + 6 (SEM) = 18 words
        assert_eq!(nw, 18);
        assert_eq!(pb[0], gcl_rs_pkt_pb_hdr_inc(SUBCH_COPY, 0x000, 1));
        assert_eq!(pb[1], 0xc7b5);
        assert_eq!(pb[2], gcl_rs_pkt_pb_hdr_inc(SUBCH_COPY, 0x400, 4));
        assert_eq!(pb[3], 0x80);
        assert_eq!(pb[4], 0x5000_1000);
        assert_eq!(pb[5], 0x80);
        assert_eq!(pb[6], 0x6000_2000);
        assert_eq!(pb[7], gcl_rs_pkt_pb_hdr_inc(SUBCH_COPY, 0x418, 2));
        assert_eq!(pb[8], 4096);
        assert_eq!(pb[9], 1);
        assert_eq!(pb[10], gcl_rs_pkt_pb_hdr_inc(SUBCH_COPY, 0x300, 1));
        assert_eq!(pb[11], 0x182);
        assert_eq!(pb[12], gcl_rs_pkt_pb_hdr_inc(SUBCH_HOST, 0x05c, 5));
        assert_eq!(pb[15], 99);
        assert_eq!(pb[17], 0x0010_0001);

        // 2D pitch copy without SET_OBJECT or semaphore.
        let desc2d = GclRsCe2CopyDesc {
            copy_class: 0,
            launch_flags: 0x18a,
            src_va: 0x80_5000_0000,
            dst_va: 0x80_6000_0000,
            line_length: 128,
            line_count: 16,
            src_pitch: 256,
            dst_pitch: 512,
            sem_va: 0,
            sem_payload: 0,
            sem_flags: 0,
        };
        let nw2d = unsafe { gcl_rs_pkt_ce2_copy_build(pb.as_mut_ptr(), 32, &desc2d) };
        // 5 (OFFSETS) + 5 (PITCH+LEN+CNT) + 2 (LAUNCH) = 12 words
        assert_eq!(nw2d, 12);
        assert_eq!(pb[5], gcl_rs_pkt_pb_hdr_inc(SUBCH_COPY, 0x410, 4));
        assert_eq!(pb[6], 256);
        assert_eq!(pb[7], 512);
        assert_eq!(pb[8], 128);
        assert_eq!(pb[9], 16);

        // Overflow and null guards.
        assert_eq!(unsafe { gcl_rs_pkt_ce2_copy_build(pb.as_mut_ptr(), 11, &desc2d) }, 0);
        assert_eq!(unsafe { gcl_rs_pkt_ce2_copy_build(ptr::null_mut(), 32, &desc2d) }, 0);
        assert_eq!(unsafe { gcl_rs_pkt_ce2_copy_build(pb.as_mut_ptr(), 32, ptr::null()) }, 0);
    }

    #[test]
    fn ce2_doorbell_tokens_and_sm_copy_u4_params() {
        let mut toks = [0u32; 6];
        assert_eq!(
            unsafe { gcl_rs_pkt_ce2_doorbell_tokens(3, 0x12, toks.as_mut_ptr(), 6) },
            6
        );
        assert_eq!(
            toks,
            [(3 << 16) | 1, (3 << 16) | 0x12, 3 << 16, (3 << 16) | 2, 0x12, 1]
        );
        assert_eq!(
            unsafe { gcl_rs_pkt_ce2_doorbell_tokens(3, 0x12, toks.as_mut_ptr(), 5) },
            0
        );

        let mut blocks = 0u32;
        let mut params = [0u8; 20];
        let n = unsafe {
            gcl_rs_pkt_sm_copy_u4_params(
                0x80_1000_0000,
                0x80_2000_0000,
                65536,
                1024,
                &mut blocks,
                params.as_mut_ptr(),
                20,
            )
        };
        assert_eq!(n, 20);
        assert_eq!(blocks, 16); // 65536 / 16 = 4096 vecs; 4096 / 256 = 16 blocks
        assert_eq!(u64::from_le_bytes(params[0..8].try_into().unwrap()), 0x80_1000_0000);
        assert_eq!(u64::from_le_bytes(params[8..16].try_into().unwrap()), 0x80_2000_0000);
        assert_eq!(u32::from_le_bytes(params[16..20].try_into().unwrap()), 4096);
    }

    #[test]
    fn qmd_v2_v3_v4_field_packing_and_qmd5_policy() {
        // QMD v2.2 packs gy|gz into qmd[13].
        let mut q2 = [0u32; 64];
        assert_eq!(
            unsafe { gcl_rs_pkt_qmd_set_cta_dims(q2.as_mut_ptr(), 64, QMD_VER_2_2, 10, 20, 3, 128, 2, 4) },
            1
        );
        assert_eq!(q2[12], 10);
        assert_eq!(q2[13], 20 | (3 << 16));
        assert_eq!(q2[18], 128 << 16);
        assert_eq!(q2[19], 2 | (4 << 16));

        // QMD v3.0 uses separate 32-bit qmd[12..14], resources, CB, and release sem.
        let mut q3 = [0u32; 64];
        q3[18] = 3 << 4;
        assert_eq!(
            unsafe { gcl_rs_pkt_qmd_set_cta_dims(q3.as_mut_ptr(), 64, QMD_VER_3_0, 100, 200, 300, 256, 1, 1) },
            1
        );
        assert_eq!((q3[12], q3[13], q3[14]), (100, 200, 300));
        assert_eq!(q3[18], (3 << 4) | (256 << 16));
        assert_eq!(q3[19], 1 | (1 << 16));

        assert_eq!(
            unsafe {
                gcl_rs_pkt_qmd_set_cb(
                    q3.as_mut_ptr(),
                    64,
                    QMD_VER_3_0,
                    0,
                    0x80_4041_0000,
                    0x1160,
                    1,
                    1,
                )
            },
            1
        );
        assert_eq!(q3[20] & 1, 1);
        assert_eq!(q3[32], 0x4041_0000);
        assert_eq!(q3[33], 0x80 | (1 << 18) | ((0x1160u32.div_ceil(16)) << 19));

        assert_eq!(
            unsafe {
                gcl_rs_pkt_qmd_set_resources(
                    q3.as_mut_ptr(),
                    64,
                    QMD_VER_3_0,
                    0x1720_0000, // GA102
                    4096,
                    32 | (2 << 8),
                    256,
                    1,
                    1,
                )
            },
            1
        );
        // Preserves CB0 valid bit in qmd[20].
        assert_eq!(q3[20] & 1, 1);
        assert_eq!((q3[20] >> 8) & 0x1ff, 32);
        assert_eq!(q3[23] >> 27, 2);

        assert_eq!(
            unsafe {
                gcl_rs_pkt_qmd_set_release_sem(
                    q3.as_mut_ptr(),
                    64,
                    QMD_VER_3_0,
                    0,
                    0x80_4040_c000,
                    77,
                    1,
                    1,
                )
            },
            1
        );
        assert_eq!(q3[24], 0x4040_c000);
        assert_eq!(q3[25], 0x80 | (1 << 19) | (1 << 23) | (1 << 30));
        assert_eq!(q3[26], 77);

        // QMD v4.0 requires 128 words (64 words rejected).
        assert_eq!(
            unsafe { gcl_rs_pkt_qmd_set_cta_dims(q3.as_mut_ptr(), 64, QMD_VER_4_0, 1, 1, 1, 1, 1, 1) },
            0
        );
        let mut q4 = [0u32; 128];
        assert_eq!(
            unsafe { gcl_rs_pkt_qmd_set_cta_dims(q4.as_mut_ptr(), 128, QMD_VER_4_0, 5, 6, 7, 32, 1, 1) },
            1
        );
        assert_eq!((q4[12], q4[13], q4[14]), (5, 6, 7));

        // qmd5 cache-invalidation policy.
        assert_eq!(gcl_rs_pkt_qmd_select_qmd5(1, 1, 0, 0), 0x3f << 26);
        assert_eq!(gcl_rs_pkt_qmd_select_qmd5(0, 1, 1, 0), 0x28 << 26);
        assert_eq!(gcl_rs_pkt_qmd_select_qmd5(0, 0, 0, 1), 0x3f << 26);
        assert_eq!(gcl_rs_pkt_qmd_select_qmd5(0, 0, 0, 0), 0);
    }

    #[test]
    fn gsp_rpc_header_framing_and_checksum_roundtrip() {
        let mut hdr = [0u8; 32];
        assert_eq!(
            unsafe {
                gcl_rs_pkt_gsp_rpc_hdr_pack(
                    hdr.as_mut_ptr(),
                    32,
                    0x1234_5678,
                    3,
                    GSP_RPC_REQUEST_RESULT,
                    0,
                )
            },
            32
        );
        assert_eq!(read_le_u32(&hdr, 0), Some(GSP_RPC_VERSION));
        assert_eq!(read_le_u32(&hdr, 4), Some(GSP_RPC_SIGNATURE));
        assert_eq!(read_le_u32(&hdr, 8), Some(35));
        assert_eq!(read_le_u32(&hdr, 12), Some(0x1234_5678));

        // Matches gsp_packet.rs exact golden test vector!
        let mut frame = vec![0xa5u8; 4096];
        let payload = [1u8, 2, 3];
        let wire = unsafe {
            gcl_rs_pkt_gsp_msg_frame_pack(
                frame.as_mut_ptr(),
                frame.len(),
                0xdead_beef,
                0x1234_5678,
                0,
                GSP_RPC_REQUEST_RESULT,
                payload.as_ptr(),
                payload.len(),
            )
        };
        assert_eq!(wire, 4096);
        assert_eq!(read_le_u32(&frame, 32), Some(0x8cca_b8e2));
        assert_eq!(unsafe { gcl_rs_pkt_gsp_checksum(frame.as_ptr(), frame.len()) }, 0);

        let mut func = 0u32;
        let mut plen = 0u32;
        let mut res = 0u32;
        assert_eq!(
            unsafe {
                gcl_rs_pkt_gsp_msg_frame_verify(
                    frame.as_ptr(),
                    frame.len(),
                    &mut func,
                    &mut plen,
                    &mut res,
                )
            },
            1
        );
        assert_eq!((func, plen, res), (0x1234_5678, 3, GSP_RPC_REQUEST_RESULT));

        // Corrupt 1 bit -> verify fails.
        frame[81] ^= 1;
        assert_eq!(
            unsafe {
                gcl_rs_pkt_gsp_msg_frame_verify(
                    frame.as_ptr(),
                    frame.len(),
                    &mut func,
                    &mut plen,
                    &mut res,
                )
            },
            0
        );
    }
}
