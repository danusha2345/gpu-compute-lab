// SPDX-License-Identifier: GPL-2.0-only
//! Trusted, single-batch GA10x diagnostics. Never accept user VAs or commands.
#![cfg_attr(not(test), no_std)]
#[allow(dead_code)]
#[cfg_attr(test, path = "../ce.rs")]
mod ce;
#[cfg_attr(test, path = "../gpfifo.rs")]
mod gpfifo;
#[allow(dead_code)]
#[cfg_attr(test, path = "../nv_mmu.rs")]
mod nv_mmu;
#[allow(dead_code)]
#[cfg_attr(test, path = "../mmu_pte.rs")]
mod mmu_pte;
#[allow(dead_code)]
#[cfg_attr(test, path = "../bar1_window.rs")]
mod bar1_window;
mod rate;

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_fifo(addr: u64, bytes: u32) -> u64 {
    gpfifo::encode(addr, bytes, false).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_leaf(addr: u64, flags: u64) -> u64 {
    use nv_mmu::{Access, Aperture, decode_pte, pte};
    if flags == 0x0600_0000_0000_0001 && addr < 1u64 << 37 {
        let attr = (addr, Aperture::Vram, Access::ReadWrite, true);
        let raw = pte(addr, attr.1, attr.2, attr.3).unwrap_or(0);
        return if decode_pte(raw) == Some(attr) {
            raw
        } else {
            0
        };
    }
    let access = match flags {
        0x0600_0000_0000_000d => Access::ReadWrite,
        0x0600_0000_0000_004d => Access::ReadOnly,
        _ => return 0,
    };
    if addr >= 1u64 << 47 {
        return 0;
    }
    let Some(raw) = pte(addr, Aperture::Sys, access, false) else {
        return 0;
    };
    // Do not grant atomic operations on a peer MMIO window.
    if decode_pte(raw) == Some((addr, Aperture::Sys, access, false)) {
        raw
    } else {
        0
    }
}

/// # Safety
/// Caller owns a buffer for 17 * 33 words. The last CE release is the
/// only completion tag. Limit every descriptor to one 4 KiB page.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_rs_batch(
    src: u64,
    dst: u64,
    sem: u64,
    len: u32,
    tag: u32,
    out: *mut u32,
) -> i32 {
    const END: u64 = 1 << 40;
    let n = u64::from(len);
    if tag == 0
        || out.is_null()
        || !out.is_aligned()
        || n == 0
        || n > 32 * 4096
        || src > END - n
        || dst > END - n
        || sem > END - 4
        || sem & 3 != 0
        || src.abs_diff(dst) < n
        || (sem < src + n && src < sem + 4)
        || (sem < dst + n && dst < sem + 4)
        || (src ^ dst) & 4095 != 0
    {
        return -22;
    }
    let mut consumed = 0u64;
    let mut words = 0usize;
    while consumed < n {
        let bytes = (4096 - ((src + consumed) & 4095)).min(n - consumed);
        let release = if consumed + bytes == n { tag } else { !tag };
        let Some(packet) =
            ce::byte_packet(src + consumed, dst + consumed, sem, bytes as u32, release)
        else {
            return -22;
        };
        unsafe { core::ptr::copy_nonoverlapping(packet.as_ptr(), out.add(words), packet.len()) };
        words += packet.len();
        consumed += bytes;
    }
    words as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn gcl_rs_pattern(tag: u32, index: u32) -> u32 {
    (tag ^ index.wrapping_mul(0x9e37_79b9)).rotate_left(index & 31)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_leaf() {
        let f = 0x0600_0000_0000_000d;
        let a = (1 << 47) - 4096;
        assert_eq!(gcl_rs_leaf(a, f), (a >> 4) | f | 128);
        assert_eq!(gcl_rs_leaf(a, f | 64), (a >> 4) | f | 192);
        for bad in [f ^ 4, f | 32, f | 128, f ^ 8, 0] {
            assert_eq!(gcl_rs_leaf(a, bad), 0);
        }
        assert_eq!(gcl_rs_leaf(a + 4096, f), 0);
        assert_eq!(gcl_rs_leaf(1, f), 0);
    }
    #[test]
    fn packet_and_guards() {
        let mut data = [u32::MAX; 17 * 33 + 2];
        for (off, n) in [
            (0, 1),
            (3, 4095),
            (1, 4096),
            (4095, 4097),
            (7, 131065),
            (0, 131072),
            (4095, 131072),
        ] {
            let count = unsafe {
                gcl_rs_batch(
                    0x1000 + off,
                    0x81000 + off,
                    0x100000,
                    n,
                    19,
                    data[1..].as_mut_ptr(),
                )
            };
            assert_eq!(count as u64, (off + u64::from(n)).div_ceil(4096) * 17);
            let mut used = 0;
            for packet in data[1..=count as usize].chunks_exact(17) {
                assert_eq!(u64::from(packet[4]), 0x1000 + off + used);
                assert_eq!(u64::from(packet[6]), 0x81000 + off + used);
                assert!((packet[4] & 4095) + packet[8] <= 4096);
                used += u64::from(packet[8]);
                assert_eq!(packet[14] == 19, used == u64::from(n));
            }
            assert_eq!(used, u64::from(n));
            assert_eq!((data[0], data[17 * 33 + 1]), (u32::MAX, u32::MAX));
        }
    }
    #[test]
    fn reject_before_first_word() {
        let mut data = [0; 17 * 33];
        for (a, b, c, n) in [
            (1, 4096, 0, 4),
            (0, 8192, 4096, 5000),
            (0, 4096, 8192, 4097),
            (0, 8192, 4096, 0),
            (0, 1 << 30, 1 << 32, 131073),
            (u64::MAX, 0, 8192, 1),
        ] {
            assert_eq!(
                unsafe { gcl_rs_batch(a, b, c, n, 1, data.as_mut_ptr()) },
                -22
            );
            assert!(data.iter().all(|v| *v == 0));
        }
    }
    #[test]
    fn local_leaf_and_ring() {
        let f = 0x0600_0000_0000_0001;
        assert_eq!(gcl_rs_leaf(0x34567000, f), f | 0x3456700 | 128);
        assert_eq!(gcl_rs_leaf(1 << 37, f), 0);
        assert_eq!(gcl_rs_fifo(0x1000, 196), 0x1000 | (49 << 42));
        assert_eq!(gcl_rs_fifo(0, 0), 0);
    }
}
