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
}
