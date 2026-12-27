//! Pure `#![no_std]` helpers for stream memory-op wait predicates,
//! memory pool accounting, 16-byte DMA alignment windows, and 2D/3D memcpy geometry.

/// Evaluates a CUDA `cuStreamWaitValue32` condition against `cur` and `val`.
///
/// Matches the CUDA driver wait flags (low nibble):
/// - `0` (`GEQ`): signed wrap-around comparison `(cur - val) as i32 >= 0`
/// - `1` (`EQ`):  `cur == val`
/// - `2` (`AND`): `(cur & val) != 0`
/// - `3` (`NOR`): `!(cur | val) != 0`
/// - default:     `cur == val`
#[inline]
pub fn check_wait_cond32(cur: u32, val: u32, flags: u32) -> bool {
    match flags & 0xF {
        0 => (cur.wrapping_sub(val) as i32) >= 0,
        1 => cur == val,
        2 => (cur & val) != 0,
        3 => !(cur | val) != 0,
        _ => cur == val,
    }
}

/// Pure accounting state for a CUDA memory pool's current and high-watermark bytes.
///
/// Field layout matches `gcl_mempool`'s stats tail in `gcl_nvcuda.c`
/// (`reserved_cur`, `reserved_high`, `used_cur`, `used_high`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemPoolStats {
    pub reserved_cur: u64,
    pub reserved_high: u64,
    pub used_cur: u64,
    pub used_high: u64,
}

impl MemPoolStats {
    pub const fn new() -> Self {
        Self {
            reserved_cur: 0,
            reserved_high: 0,
            used_cur: 0,
            used_high: 0,
        }
    }

    #[inline]
    pub fn on_alloc(&mut self, bytes: u64) {
        self.used_cur = self.used_cur.saturating_add(bytes);
        if self.used_cur > self.used_high {
            self.used_high = self.used_cur;
        }
        self.reserved_cur = self.reserved_cur.saturating_add(bytes);
        if self.reserved_cur > self.reserved_high {
            self.reserved_high = self.reserved_cur;
        }
    }

    #[inline]
    pub fn on_free(&mut self, bytes: u64) {
        self.used_cur = self.used_cur.saturating_sub(bytes);
        self.reserved_cur = self.reserved_cur.saturating_sub(bytes);
    }

    /// Resets the requested high-watermark attribute (`6` = `RESERVED_HIGH`, `8` = `USED_HIGH`).
    #[inline]
    pub fn reset_high_attr(&mut self, attr: i32) -> bool {
        match attr {
            6 => {
                self.reserved_high = self.reserved_cur;
                true
            }
            8 => {
                self.used_high = self.used_cur;
                true
            }
            _ => false,
        }
    }
}

/// A 16-byte aligned transfer window covering `[off, off + byte_count)` inside a buffer.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Align16Window {
    pub lead: usize,
    pub aligned_off: u64,
    pub padded_len: usize,
}

/// Computes the 16-byte aligned transfer window covering `[off, off + byte_count)`
/// if it fits within `buf_len` without overflow; returns `None` otherwise.
#[inline]
pub fn compute_align16_window(
    off: u64,
    byte_count: usize,
    buf_len: u64,
) -> Option<Align16Window> {
    if byte_count == 0 {
        return None;
    }
    let lead = (off & 15) as usize;
    let aligned_off = off - lead as u64;
    let span = lead.checked_add(byte_count)?;
    let padded_len = span.checked_add(15)? & !15usize;
    let end = aligned_off.checked_add(padded_len as u64)?;
    if end > buf_len {
        return None;
    }
    Some(Align16Window {
        lead,
        aligned_off,
        padded_len,
    })
}

/// Validated geometry plan for a 2D memcpy (`cuMemcpy2D*`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memcpy2DPlan {
    pub src_pitch: usize,
    pub dst_pitch: usize,
    pub row_bytes: usize,
    pub height: usize,
    pub is_contiguous: i32,
    pub total_bytes: usize,
}

/// Validates and normalizes 2D memcpy geometry.
/// A `0` pitch defaults to `width_in_bytes`.
#[inline]
pub fn plan_memcpy2d(
    width_in_bytes: usize,
    height: usize,
    src_pitch: usize,
    dst_pitch: usize,
) -> Option<Memcpy2DPlan> {
    if width_in_bytes == 0 || height == 0 {
        return None;
    }
    let sp = if src_pitch == 0 { width_in_bytes } else { src_pitch };
    let dp = if dst_pitch == 0 { width_in_bytes } else { dst_pitch };
    if sp < width_in_bytes || dp < width_in_bytes {
        return None;
    }
    let total_bytes = width_in_bytes.checked_mul(height)?;
    let is_contiguous = if height == 1 || (sp == width_in_bytes && dp == width_in_bytes) {
        1
    } else {
        0
    };
    Some(Memcpy2DPlan {
        src_pitch: sp,
        dst_pitch: dp,
        row_bytes: width_in_bytes,
        height,
        is_contiguous,
        total_bytes,
    })
}

/// Validated geometry plan for a 3D memcpy (`cuMemcpy3D*`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memcpy3DPlan {
    pub src_pitch: usize,
    pub dst_pitch: usize,
    pub src_slice_pitch: usize,
    pub dst_slice_pitch: usize,
    pub row_bytes: usize,
    pub height: usize,
    pub depth: usize,
    pub is_contiguous_2d: i32,
    pub is_contiguous_3d: i32,
    pub total_bytes: usize,
}

/// Validates and normalizes 3D memcpy geometry.
/// `0` pitch defaults to `width_in_bytes`; `0` `src_height`/`dst_height` defaults to `height`.
#[inline]
pub fn plan_memcpy3d(
    width_in_bytes: usize,
    height: usize,
    depth: usize,
    src_pitch: usize,
    src_height: usize,
    dst_pitch: usize,
    dst_height: usize,
) -> Option<Memcpy3DPlan> {
    if depth == 0 {
        return None;
    }
    let p2d = plan_memcpy2d(width_in_bytes, height, src_pitch, dst_pitch)?;
    let sh = if src_height == 0 { height } else { src_height };
    let dh = if dst_height == 0 { height } else { dst_height };
    if sh < height || dh < height {
        return None;
    }
    let src_slice_pitch = p2d.src_pitch.checked_mul(sh)?;
    let dst_slice_pitch = p2d.dst_pitch.checked_mul(dh)?;
    let total_bytes = p2d.total_bytes.checked_mul(depth)?;
    let is_contiguous_3d = if depth == 1
        || (p2d.is_contiguous != 0 && sh == height && dh == height)
    {
        1
    } else {
        0
    };
    Some(Memcpy3DPlan {
        src_pitch: p2d.src_pitch,
        dst_pitch: p2d.dst_pitch,
        src_slice_pitch,
        dst_slice_pitch,
        row_bytes: width_in_bytes,
        height,
        depth,
        is_contiguous_2d: p2d.is_contiguous,
        is_contiguous_3d,
        total_bytes,
    })
}

/// Returns bytes-per-element for a CUDA `CUarray_format` value.
#[inline]
pub const fn array_bpe(fmt: i32) -> u32 {
    match fmt {
        0x20 | 0x03 | 0x0a => 4,
        0x02 | 0x09 | 0x10 => 2,
        _ => 1,
    }
}

pub const D2D_2D_DISJOINT_FWD: u32 = 0;
pub const D2D_2D_NOOP: u32 = 1;
pub const D2D_2D_REV_ROWS: u32 = 2;
pub const D2D_2D_OVERLAP_BOUNCE: u32 = 3;

/// Plans how a 2D device-to-device copy should handle potential address overlap.
///
/// Returns:
/// - `0` (`D2D_2D_DISJOINT_FWD`): disjoint or safe forward row-by-row (`dd <= sd && dp <= sp`)
/// - `1` (`D2D_2D_NOOP`): empty copy or identical `(sd == dd && sp == dp)`
/// - `2` (`D2D_2D_REV_ROWS`): overlapping and safe reverse row-by-row (`dd >= sd && dp >= sp`)
/// - `3` (`D2D_2D_OVERLAP_BOUNCE`): overlapping with crossing pitches or address overflow
#[inline]
pub fn plan_d2d_2d_overlap(
    sd: u64,
    dd: u64,
    sp: usize,
    dp: usize,
    width: usize,
    height: usize,
) -> u32 {
    if width == 0 || height == 0 {
        return D2D_2D_NOOP;
    }
    let s_span = ((height as u64) - 1)
        .checked_mul(sp as u64)
        .and_then(|v| v.checked_add(width as u64));
    let d_span = ((height as u64) - 1)
        .checked_mul(dp as u64)
        .and_then(|v| v.checked_add(width as u64));
    let s_end = s_span.and_then(|s| sd.checked_add(s));
    let d_end = d_span.and_then(|d| dd.checked_add(d));
    let ovf = s_end.is_none() || d_end.is_none();
    let overlaps = match (s_end, d_end) {
        (Some(se), Some(de)) => dd < se && sd < de,
        _ => true,
    };
    if !overlaps {
        return D2D_2D_DISJOINT_FWD;
    }
    if dd == sd && dp == sp {
        return D2D_2D_NOOP;
    }
    if !ovf && dd >= sd && dp >= sp {
        return D2D_2D_REV_ROWS;
    }
    if !ovf && dd <= sd && dp <= sp {
        return D2D_2D_DISJOINT_FWD;
    }
    D2D_2D_OVERLAP_BOUNCE
}

/// Validates and plans a 2D device memset (`cuMemsetD2D8/16/32`).
///
/// Returns `Some((is_contiguous, total_elements))` where `total_elements = width * height`,
/// or `None` if `elem_bytes` is not in `{1, 2, 4}`, `pitch < width * elem_bytes` (when `height > 1`),
/// or any size/address calculation overflows.
#[inline]
pub fn plan_memset2d(
    dst: u64,
    pitch: usize,
    width: usize,
    height: usize,
    elem_bytes: usize,
) -> Option<(bool, u64)> {
    if !matches!(elem_bytes, 1 | 2 | 4) {
        return None;
    }
    if width == 0 || height == 0 {
        return Some((true, 0));
    }
    let row_bytes = (width as u64).checked_mul(elem_bytes as u64)?;
    let pitch_u64 = pitch as u64;
    if height > 1 && pitch_u64 < row_bytes {
        return None;
    }
    let total_elems = (width as u64).checked_mul(height as u64)?;
    let is_contiguous = height == 1 || pitch_u64 == row_bytes;
    if is_contiguous {
        let total_bytes = total_elems.checked_mul(elem_bytes as u64)?;
        dst.checked_add(total_bytes)?;
    } else {
        let span = ((height as u64) - 1)
            .checked_mul(pitch_u64)?
            .checked_add(row_bytes)?;
        dst.checked_add(span)?;
    }
    Some((is_contiguous, total_elems))
}

pub const MEMSET_SRC_SEED: u32 = 0;
pub const MEMSET_SRC_DST: u32 = 1;
pub const MEMSET_ZERO_DIRECT_MAX: usize = 262_144;

/// A single DMA copy step emitted by [`plan_memset_doubling`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GclMemsetStep {
    pub dst_off: u64,
    pub len: u64,
    pub src_kind: u32,
    pub _pad: u32,
}

const _: () = {
    assert!(core::mem::size_of::<GclMemsetStep>() == 24);
};

/// Plans the DMA copy steps for `gcl_memset_gr_async`:
/// - `is_zero && bytes <= 256 KiB`: direct chunks from the permanent zero slice (`MEMSET_SRC_SEED`).
/// - `is_zero && bytes > 256 KiB`: seed `zero_slice_bytes` from `MEMSET_SRC_SEED`, then double from `MEMSET_SRC_DST`.
/// - `!is_zero`: seed `min(bytes, nonzero_seed_bytes)` from `MEMSET_SRC_SEED`, then double from `MEMSET_SRC_DST`.
///
/// Returns the number of steps written into `out_steps`, or `0` on invalid inputs or insufficient capacity.
pub fn plan_memset_doubling(
    bytes: usize,
    is_zero: bool,
    zero_slice_bytes: usize,
    nonzero_seed_bytes: usize,
    out_steps: &mut [GclMemsetStep],
) -> u32 {
    if bytes == 0 || out_steps.is_empty() {
        return 0;
    }
    let mut n: usize = 0;
    if is_zero {
        if zero_slice_bytes == 0 {
            return 0;
        }
        if bytes <= MEMSET_ZERO_DIRECT_MAX {
            let mut zoff: usize = 0;
            while zoff < bytes {
                if n >= out_steps.len() {
                    return 0;
                }
                let chunk = (bytes - zoff).min(zero_slice_bytes);
                out_steps[n] = GclMemsetStep {
                    dst_off: zoff as u64,
                    len: chunk as u64,
                    src_kind: MEMSET_SRC_SEED,
                    _pad: 0,
                };
                n += 1;
                zoff += chunk;
            }
            return n as u32;
        }
        let seed = zero_slice_bytes.min(bytes);
        out_steps[0] = GclMemsetStep {
            dst_off: 0,
            len: seed as u64,
            src_kind: MEMSET_SRC_SEED,
            _pad: 0,
        };
        n = 1;
        let mut filled = seed;
        while filled < bytes {
            let step = (bytes - filled).min(filled) & !15usize;
            if step == 0 {
                break;
            }
            if n >= out_steps.len() {
                return 0;
            }
            out_steps[n] = GclMemsetStep {
                dst_off: filled as u64,
                len: step as u64,
                src_kind: MEMSET_SRC_DST,
                _pad: 0,
            };
            n += 1;
            filled += step;
        }
        return n as u32;
    }

    if nonzero_seed_bytes == 0 {
        return 0;
    }
    let seed = bytes.min(nonzero_seed_bytes);
    out_steps[0] = GclMemsetStep {
        dst_off: 0,
        len: seed as u64,
        src_kind: MEMSET_SRC_SEED,
        _pad: 0,
    };
    n = 1;
    let mut filled = seed;
    while filled < bytes {
        let step = (bytes - filled).min(filled) & !15usize;
        if step == 0 {
            break;
        }
        if n >= out_steps.len() {
            return 0;
        }
        out_steps[n] = GclMemsetStep {
            dst_off: filled as u64,
            len: step as u64,
            src_kind: MEMSET_SRC_DST,
            _pad: 0,
        };
        n += 1;
        filled += step;
    }
    n as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_cond32_all_modes_and_wraparound() {
        assert!(check_wait_cond32(5, 5, 0));
        assert!(check_wait_cond32(6, 5, 0));
        assert!(!check_wait_cond32(4, 5, 0));
        assert!(check_wait_cond32(0, u32::MAX, 0));
        assert!(!check_wait_cond32(u32::MAX, 0, 0));
        assert!(check_wait_cond32(10, 5, 0x100));

        assert!(check_wait_cond32(42, 42, 1));
        assert!(!check_wait_cond32(41, 42, 1));
        assert!(check_wait_cond32(42, 42, 9));
        assert!(!check_wait_cond32(43, 42, 9));

        assert!(check_wait_cond32(0b1010, 0b0010, 2));
        assert!(!check_wait_cond32(0b1010, 0b0101, 2));

        assert!(check_wait_cond32(0, 0, 3));
        assert!(!check_wait_cond32(u32::MAX, 0, 3));
        assert!(check_wait_cond32(0x0000_FFFF, 0x00FF_0000, 3));
        assert!(!check_wait_cond32(0xFFFF_0000, 0x0000_FFFF, 3));
    }

    #[test]
    fn mempool_stats_alloc_free_and_reset_attrs() {
        let mut s = MemPoolStats::new();
        s.on_alloc(4096);
        assert_eq!(s.used_cur, 4096);
        assert_eq!(s.used_high, 4096);
        assert_eq!(s.reserved_cur, 4096);
        assert_eq!(s.reserved_high, 4096);

        s.on_alloc(2048);
        assert_eq!(s.used_cur, 6144);
        assert_eq!(s.used_high, 6144);
        assert_eq!(s.reserved_cur, 6144);
        assert_eq!(s.reserved_high, 6144);

        s.on_free(4096);
        assert_eq!(s.used_cur, 2048);
        assert_eq!(s.used_high, 6144);
        assert_eq!(s.reserved_cur, 2048);
        assert_eq!(s.reserved_high, 6144);

        assert!(!s.reset_high_attr(5));
        assert!(s.reset_high_attr(8));
        assert_eq!(s.used_high, 2048);
        assert_eq!(s.reserved_high, 6144);
        assert!(s.reset_high_attr(6));
        assert_eq!(s.reserved_high, 2048);

        s.on_free(99999);
        assert_eq!(s.used_cur, 0);
        assert_eq!(s.reserved_cur, 0);
    }

    #[test]
    fn align16_window_aligned_unaligned_oob_and_overflow() {
        assert_eq!(
            compute_align16_window(32, 64, 128),
            Some(Align16Window {
                lead: 0,
                aligned_off: 32,
                padded_len: 64,
            })
        );
        assert_eq!(
            compute_align16_window(5, 10, 32),
            Some(Align16Window {
                lead: 5,
                aligned_off: 0,
                padded_len: 16,
            })
        );
        assert_eq!(compute_align16_window(0, 0, 64), None);
        assert_eq!(compute_align16_window(5, 12, 16), None);
        assert_eq!(compute_align16_window(1, usize::MAX, u64::MAX), None);
        assert_eq!(compute_align16_window(u64::MAX - 3, 16, u64::MAX), None);
    }

    #[test]
    fn memcpy2d_plan_valid_default_pitched_and_invalid() {
        assert_eq!(
            plan_memcpy2d(64, 4, 0, 0),
            Some(Memcpy2DPlan {
                src_pitch: 64,
                dst_pitch: 64,
                row_bytes: 64,
                height: 4,
                is_contiguous: 1,
                total_bytes: 256,
            })
        );
        assert_eq!(
            plan_memcpy2d(64, 4, 128, 64),
            Some(Memcpy2DPlan {
                src_pitch: 128,
                dst_pitch: 64,
                row_bytes: 64,
                height: 4,
                is_contiguous: 0,
                total_bytes: 256,
            })
        );
        // Single row is contiguous even with larger pitch
        assert_eq!(plan_memcpy2d(64, 1, 128, 256).unwrap().is_contiguous, 1);
        // Reject invalid dims / pitch < width / overflow
        assert_eq!(plan_memcpy2d(0, 4, 0, 0), None);
        assert_eq!(plan_memcpy2d(64, 0, 0, 0), None);
        assert_eq!(plan_memcpy2d(64, 4, 32, 64), None);
        assert_eq!(plan_memcpy2d(64, 4, 64, 32), None);
        assert_eq!(plan_memcpy2d(usize::MAX, 2, 0, 0), None);
    }

    #[test]
    fn memcpy3d_plan_valid_default_pitched_and_invalid() {
        assert_eq!(
            plan_memcpy3d(16, 4, 3, 0, 0, 0, 0),
            Some(Memcpy3DPlan {
                src_pitch: 16,
                dst_pitch: 16,
                src_slice_pitch: 64,
                dst_slice_pitch: 64,
                row_bytes: 16,
                height: 4,
                depth: 3,
                is_contiguous_2d: 1,
                is_contiguous_3d: 1,
                total_bytes: 192,
            })
        );
        let p = plan_memcpy3d(16, 4, 3, 16, 8, 16, 4).unwrap();
        assert_eq!(p.is_contiguous_2d, 1);
        assert_eq!(p.is_contiguous_3d, 0);
        assert_eq!(p.src_slice_pitch, 128);
        assert_eq!(p.dst_slice_pitch, 64);
        assert_eq!(p.total_bytes, 192);

        // Single depth slice is contiguous_3d if 2D is contiguous
        let p1 = plan_memcpy3d(16, 4, 1, 16, 8, 16, 8).unwrap();
        assert_eq!(p1.is_contiguous_3d, 1);

        // Invalid depth / height / overflow
        assert_eq!(plan_memcpy3d(16, 4, 0, 0, 0, 0, 0), None);
        assert_eq!(plan_memcpy3d(16, 4, 2, 16, 2, 16, 4), None);
        assert_eq!(plan_memcpy3d(16, 4, 2, 16, 4, 16, 2), None);
        assert_eq!(plan_memcpy3d(usize::MAX / 2, 2, 2, 0, 0, 0, 0), None);
    }

    #[test]
    fn array_bpe_all_cuda_formats() {
        assert_eq!(array_bpe(0x01), 1); // UNSIGNED_INT8
        assert_eq!(array_bpe(0x08), 1); // SIGNED_INT8
        assert_eq!(array_bpe(0x02), 2); // UNSIGNED_INT16
        assert_eq!(array_bpe(0x09), 2); // SIGNED_INT16
        assert_eq!(array_bpe(0x10), 2); // HALF
        assert_eq!(array_bpe(0x03), 4); // UNSIGNED_INT32
        assert_eq!(array_bpe(0x0a), 4); // SIGNED_INT32
        assert_eq!(array_bpe(0x20), 4); // FLOAT
        assert_eq!(array_bpe(0x99), 1); // unknown fallback
    }

    #[test]
    fn d2d_2d_overlap_all_cases() {
        // Empty -> noop
        assert_eq!(plan_d2d_2d_overlap(0x1000, 0x2000, 64, 64, 0, 4), D2D_2D_NOOP);
        assert_eq!(plan_d2d_2d_overlap(0x1000, 0x2000, 64, 64, 32, 0), D2D_2D_NOOP);
        // Disjoint -> disjoint_fwd
        assert_eq!(plan_d2d_2d_overlap(0x1000, 0x2000, 64, 64, 32, 4), D2D_2D_DISJOINT_FWD);
        // Identical -> noop
        assert_eq!(plan_d2d_2d_overlap(0x1000, 0x1000, 64, 64, 32, 4), D2D_2D_NOOP);
        // Overlap with dd >= sd && dp >= sp -> rev_rows
        assert_eq!(plan_d2d_2d_overlap(0x1000, 0x1020, 64, 64, 32, 4), D2D_2D_REV_ROWS);
        assert_eq!(plan_d2d_2d_overlap(0x1000, 0x1000, 64, 128, 32, 4), D2D_2D_REV_ROWS);
        // Overlap with dd <= sd && dp <= sp -> disjoint_fwd (forward safe)
        assert_eq!(plan_d2d_2d_overlap(0x1020, 0x1000, 64, 64, 32, 4), D2D_2D_DISJOINT_FWD);
        assert_eq!(plan_d2d_2d_overlap(0x1000, 0x1000, 128, 64, 32, 4), D2D_2D_DISJOINT_FWD);
        // Crossing pitches with overlap -> bounce
        assert_eq!(plan_d2d_2d_overlap(0x1000, 0x1010, 128, 64, 32, 4), D2D_2D_OVERLAP_BOUNCE);
        assert_eq!(plan_d2d_2d_overlap(0x1010, 0x1000, 64, 128, 32, 4), D2D_2D_OVERLAP_BOUNCE);
        // Address overflow -> bounce
        assert_eq!(plan_d2d_2d_overlap(u64::MAX - 8, 0x1000, 64, 64, 32, 4), D2D_2D_OVERLAP_BOUNCE);
    }

    #[test]
    fn plan_memset2d_contig_pitched_and_invalid() {
        // Contiguous 8/16/32-bit
        assert_eq!(plan_memset2d(0x1000, 64, 64, 4, 1), Some((true, 256)));
        assert_eq!(plan_memset2d(0x1000, 128, 64, 4, 2), Some((true, 256)));
        assert_eq!(plan_memset2d(0x1000, 256, 64, 4, 4), Some((true, 256)));
        // Height == 1 is contiguous even if pitch == 0 or pitch > row_bytes
        assert_eq!(plan_memset2d(0x1000, 0, 64, 1, 4), Some((true, 64)));
        assert_eq!(plan_memset2d(0x1000, 512, 64, 1, 4), Some((true, 64)));
        // Pitched
        assert_eq!(plan_memset2d(0x1000, 128, 64, 4, 1), Some((false, 256)));
        assert_eq!(plan_memset2d(0x1000, 256, 64, 4, 2), Some((false, 256)));
        // Empty
        assert_eq!(plan_memset2d(0x1000, 0, 0, 4, 4), Some((true, 0)));
        assert_eq!(plan_memset2d(0x1000, 0, 4, 0, 4), Some((true, 0)));
        // Invalid elem_bytes / pitch < row_bytes / overflow
        assert_eq!(plan_memset2d(0x1000, 64, 64, 4, 3), None);
        assert_eq!(plan_memset2d(0x1000, 64, 64, 4, 0), None);
        assert_eq!(plan_memset2d(0x1000, 32, 64, 4, 1), None);
        assert_eq!(plan_memset2d(0x1000, 64, 64, 4, 2), None);
        assert_eq!(plan_memset2d(u64::MAX - 8, 64, 64, 4, 1), None);
    }

    #[test]
    fn plan_memset_doubling_zero_direct_large_and_nonzero() {
        let mut steps = [GclMemsetStep::default(); 64];

        // Path A: small zero fill (<= 256 KiB) -> direct chunks from zero slice
        let n = plan_memset_doubling(150_000, true, 65_536, 4096, &mut steps);
        assert_eq!(n, 3);
        assert_eq!(steps[0], GclMemsetStep { dst_off: 0, len: 65_536, src_kind: MEMSET_SRC_SEED, _pad: 0 });
        assert_eq!(steps[1], GclMemsetStep { dst_off: 65_536, len: 65_536, src_kind: MEMSET_SRC_SEED, _pad: 0 });
        assert_eq!(steps[2], GclMemsetStep { dst_off: 131_072, len: 18_928, src_kind: MEMSET_SRC_SEED, _pad: 0 });

        // Path B: large zero fill (> 256 KiB, e.g. 512 KiB) -> 64K seed + 64K + 128K + 256K doubling
        let n2 = plan_memset_doubling(524_288, true, 65_536, 4096, &mut steps);
        assert_eq!(n2, 4);
        assert_eq!(steps[0], GclMemsetStep { dst_off: 0, len: 65_536, src_kind: MEMSET_SRC_SEED, _pad: 0 });
        assert_eq!(steps[1], GclMemsetStep { dst_off: 65_536, len: 65_536, src_kind: MEMSET_SRC_DST, _pad: 0 });
        assert_eq!(steps[2], GclMemsetStep { dst_off: 131_072, len: 131_072, src_kind: MEMSET_SRC_DST, _pad: 0 });
        assert_eq!(steps[3], GclMemsetStep { dst_off: 262_144, len: 262_144, src_kind: MEMSET_SRC_DST, _pad: 0 });

        // Path C: non-zero fill (e.g. 20480 B) -> 4096 seed + 4096 + 8192 + 4096
        let n3 = plan_memset_doubling(20_480, false, 65_536, 4096, &mut steps);
        assert_eq!(n3, 4);
        assert_eq!(steps[0], GclMemsetStep { dst_off: 0, len: 4096, src_kind: MEMSET_SRC_SEED, _pad: 0 });
        assert_eq!(steps[1], GclMemsetStep { dst_off: 4096, len: 4096, src_kind: MEMSET_SRC_DST, _pad: 0 });
        assert_eq!(steps[2], GclMemsetStep { dst_off: 8192, len: 8192, src_kind: MEMSET_SRC_DST, _pad: 0 });
        assert_eq!(steps[3], GclMemsetStep { dst_off: 16384, len: 4096, src_kind: MEMSET_SRC_DST, _pad: 0 });

        // Non-zero small (<= seed) -> single seed step
        let n4 = plan_memset_doubling(256, false, 65_536, 4096, &mut steps);
        assert_eq!(n4, 1);
        assert_eq!(steps[0], GclMemsetStep { dst_off: 0, len: 256, src_kind: MEMSET_SRC_SEED, _pad: 0 });

        // Edge cases: zero bytes, zero slice/seed, insufficient output capacity
        assert_eq!(plan_memset_doubling(0, true, 65_536, 4096, &mut steps), 0);
        assert_eq!(plan_memset_doubling(1024, true, 0, 4096, &mut steps), 0);
        assert_eq!(plan_memset_doubling(1024, false, 65_536, 0, &mut steps), 0);
        let mut tiny = [GclMemsetStep::default(); 2];
        assert_eq!(plan_memset_doubling(524_288, true, 65_536, 4096, &mut tiny), 0);
    }

    #[test]
    fn d2d_2d_overlap_single_row_and_exact_boundary() {
        // Touching but non-overlapping single row
        assert_eq!(plan_d2d_2d_overlap(0x1000, 0x1040, 64, 64, 64, 1), D2D_2D_DISJOINT_FWD);
        assert_eq!(plan_d2d_2d_overlap(0x1040, 0x1000, 64, 64, 64, 1), D2D_2D_DISJOINT_FWD);
        // Overlapping by 1 byte on single row
        assert_eq!(plan_d2d_2d_overlap(0x1000, 0x103F, 64, 64, 64, 1), D2D_2D_REV_ROWS);
        assert_eq!(plan_d2d_2d_overlap(0x103F, 0x1000, 64, 64, 64, 1), D2D_2D_DISJOINT_FWD);
    }

    #[test]
    fn plan_memset_doubling_256k_boundary_and_unaligned_tail() {
        let mut steps = [GclMemsetStep::default(); 64];
        // Exact 256 KiB stays on Path A (4 direct zero-slice chunks)
        let n_exact = plan_memset_doubling(MEMSET_ZERO_DIRECT_MAX, true, 65_536, 4096, &mut steps);
        assert_eq!(n_exact, 4);
        assert!(steps[..4].iter().all(|s| s.src_kind == MEMSET_SRC_SEED && s.len == 65_536));

        // 256 KiB + 16 B switches to Path B (1 seed + 3 doubling steps: 64K, 128K, 16)
        let n_over = plan_memset_doubling(MEMSET_ZERO_DIRECT_MAX + 16, true, 65_536, 4096, &mut steps);
        assert_eq!(n_over, 4);
        assert_eq!(steps[0].src_kind, MEMSET_SRC_SEED);
        assert_eq!(steps[1], GclMemsetStep { dst_off: 65_536, len: 65_536, src_kind: MEMSET_SRC_DST, _pad: 0 });
        assert_eq!(steps[2], GclMemsetStep { dst_off: 131_072, len: 131_072, src_kind: MEMSET_SRC_DST, _pad: 0 });
        assert_eq!(steps[3], GclMemsetStep { dst_off: 262_144, len: 16, src_kind: MEMSET_SRC_DST, _pad: 0 });

        // Unaligned tail (< 16 B remainder) terminates cleanly without infinite loop
        let n_tail = plan_memset_doubling(4096 + 8, false, 65_536, 4096, &mut steps);
        assert_eq!(n_tail, 1);
        assert_eq!(steps[0], GclMemsetStep { dst_off: 0, len: 4096, src_kind: MEMSET_SRC_SEED, _pad: 0 });
    }
}
