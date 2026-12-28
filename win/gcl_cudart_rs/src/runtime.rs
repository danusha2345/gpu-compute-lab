//! Runtime buffer lookup, event timing, P2P validation, fatbin span math, and version helpers.

use crate::errors::{CUDA_ERROR_INVALID_VALUE, CUDA_SUCCESS};

pub const CUDA_RUNTIME_VERSION: i32 = 12080;
pub const CUDA_DRIVER_VERSION: i32 = 12080;
pub const FATBIN_MAGIC: u32 = 0xba55_ed50;

/// Matches `struct gcl_win_buf` in `win/gcl_kmdf/gcl_cudart_win.c`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GclWinBuf {
    pub id: u32,
    pub va: u64,
    pub len: usize,
    pub dev: i32,
    pub used: i32,
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(core::mem::size_of::<GclWinBuf>() == 32);

/// Find a buffer containing `addr` on a specific device `dev`.
/// Returns `(index, byte_offset)` if found.
pub fn find_buf_on_dev(bufs: &[GclWinBuf], addr: u64, dev: i32) -> Option<(usize, u64)> {
    for (i, b) in bufs.iter().enumerate() {
        if b.used != 0 && b.dev == dev {
            if let Some(end) = b.va.checked_add(b.len as u64) {
                if addr >= b.va && addr < end {
                    return Some((i, addr - b.va));
                }
            }
        }
    }
    None
}

/// Find a buffer containing `addr`, checking `cur_dev` first, then `0..ndevs`.
pub fn find_buf_any(
    bufs: &[GclWinBuf],
    addr: u64,
    cur_dev: i32,
    ndevs: i32,
) -> Option<(usize, u64)> {
    if let Some(hit) = find_buf_on_dev(bufs, addr, cur_dev) {
        return Some(hit);
    }
    for d in 0..ndevs {
        if d == cur_dev {
            continue;
        }
        if let Some(hit) = find_buf_on_dev(bufs, addr, d) {
            return Some(hit);
        }
    }
    None
}

/// Compute elapsed time in milliseconds between two QPC timestamps.
pub fn event_elapsed_ms(
    start_ts: i64,
    start_recorded: bool,
    end_ts: i64,
    end_recorded: bool,
    freq: i64,
) -> Option<f32> {
    if !start_recorded || !end_recorded || freq <= 0 {
        return None;
    }
    let delta = end_ts.wrapping_sub(start_ts) as f64;
    Some(((delta * 1000.0) / (freq as f64)) as f32)
}

/// Validate `cudaDeviceCanAccessPeer(device, peer_device)` and return `(cudaError_t, can_access)`.
pub const fn check_peer_access(device: i32, peer_device: i32, ndevs: i32) -> (i32, i32) {
    if ndevs <= 0 || device < 0 || device >= ndevs || peer_device < 0 || peer_device >= ndevs {
        return (CUDA_ERROR_INVALID_VALUE, 0);
    }
    (CUDA_SUCCESS, if device != peer_device { 1 } else { 0 })
}

/// Validate `cudaDeviceEnablePeerAccess` / `cudaDeviceDisablePeerAccess`.
pub const fn validate_peer_toggle(
    cur_dev: i32,
    peer_device: i32,
    ndevs: i32,
    disallow_self: bool,
) -> i32 {
    if ndevs <= 0 || peer_device < 0 || peer_device >= ndevs {
        return CUDA_ERROR_INVALID_VALUE;
    }
    if disallow_self && peer_device == cur_dev {
        return CUDA_ERROR_INVALID_VALUE;
    }
    CUDA_SUCCESS
}

/// Checked fatbin total span (`header_size + fat_size`) from the first 16 bytes of a fatbin.
pub fn fatbin_checked_span(hdr16: &[u8]) -> usize {
    if hdr16.len() < 16 {
        return 0;
    }
    let magic = u32::from_le_bytes([hdr16[0], hdr16[1], hdr16[2], hdr16[3]]);
    if magic != FATBIN_MAGIC {
        return 0;
    }
    let hsz = u16::from_le_bytes([hdr16[6], hdr16[7]]) as usize;
    if hsz < 16 {
        return 0;
    }
    let fsz = u64::from_le_bytes([
        hdr16[8], hdr16[9], hdr16[10], hdr16[11], hdr16[12], hdr16[13], hdr16[14], hdr16[15],
    ]);
    let Ok(fsz_usize) = usize::try_from(fsz) else {
        return 0;
    };
    hsz.checked_add(fsz_usize).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_lookup_prefers_current_device_and_checks_bounds() {
        let bufs = [
            GclWinBuf { id: 1, va: 0x1000, len: 0x200, dev: 1, used: 1 },
            GclWinBuf { id: 2, va: 0x1000, len: 0x400, dev: 0, used: 1 },
            GclWinBuf { id: 3, va: 0x2000, len: 0x100, dev: 0, used: 0 },
        ];
        // Current dev 0 hit preferred over dev 1 at same VA
        assert_eq!(find_buf_any(&bufs, 0x1050, 0, 2), Some((1, 0x50)));
        // Current dev 1 hit
        assert_eq!(find_buf_any(&bufs, 0x1050, 1, 2), Some((0, 0x50)));
        // Beyond dev 1 len falls back to dev 0
        assert_eq!(find_buf_any(&bufs, 0x1300, 1, 2), Some((1, 0x300)));
        // Unused entry ignored
        assert_eq!(find_buf_any(&bufs, 0x2010, 0, 2), None);
        // End boundary exclusive
        assert_eq!(find_buf_on_dev(&bufs, 0x1400, 0), None);
    }

    #[test]
    fn event_elapsed_time_and_peer_validation() {
        let ms = event_elapsed_ms(1_000_000, true, 1_025_000, true, 10_000_000).unwrap();
        assert!((ms - 2.5).abs() < 1e-5);
        assert!(event_elapsed_ms(0, false, 100, true, 1000).is_none());
        assert!(event_elapsed_ms(0, true, 100, false, 1000).is_none());
        assert!(event_elapsed_ms(0, true, 100, true, 0).is_none());

        assert_eq!(check_peer_access(0, 1, 2), (CUDA_SUCCESS, 1));
        assert_eq!(check_peer_access(0, 0, 2), (CUDA_SUCCESS, 0));
        assert_eq!(check_peer_access(0, 2, 2), (CUDA_ERROR_INVALID_VALUE, 0));
        assert_eq!(validate_peer_toggle(0, 1, 2, true), CUDA_SUCCESS);
        assert_eq!(validate_peer_toggle(0, 0, 2, true), CUDA_ERROR_INVALID_VALUE);
        assert_eq!(validate_peer_toggle(0, 0, 2, false), CUDA_SUCCESS);
    }

    #[test]
    fn fatbin_span_validation() {
        let mut hdr = [0u8; 16];
        hdr[0..4].copy_from_slice(&FATBIN_MAGIC.to_le_bytes());
        hdr[6..8].copy_from_slice(&16u16.to_le_bytes());
        hdr[8..16].copy_from_slice(&4096u64.to_le_bytes());
        assert_eq!(fatbin_checked_span(&hdr), 4112);

        // Overflow rejected
        hdr[8..16].copy_from_slice(&u64::MAX.to_le_bytes());
        assert_eq!(fatbin_checked_span(&hdr), 0);

        // Bad magic rejected
        hdr[0] = 0;
        assert_eq!(fatbin_checked_span(&hdr), 0);
    }
}
