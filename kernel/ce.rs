//! GA10x C7B5, subchannel 4. One virtual pitch-to-pitch transfer,
//! SYS flush and a separate one-word completion release. No physical mode.
pub const CLASS: u32 = 0xc7b5;
pub const DWORDS: usize = 17;

fn method(offset: u32, count: u32) -> u32 {
    (1 << 29) | (count << 16) | (4 << 13) | (offset >> 2)
}

/// Private diagnostic subset. The caller owns all mappings. Restrict the
/// address space and length even though the hardware fields allow more.
pub fn packet(src: u64, dst: u64, sem: u64, len: u32, tag: u32) -> Option<[u32; DWORDS]> {
    if (src | dst | u64::from(len)) & 3 != 0 {
        return None;
    }
    byte_packet(src, dst, sem, len, tag)
}

/// The CPU model and the direct GA102 channel use byte lengths. The release writes
/// one aligned word. The caller checks mapping and page boundaries.
pub fn byte_packet(src: u64, dst: u64, sem: u64, len: u32, tag: u32) -> Option<[u32; DWORDS]> {
    if len > 4096 {
        return None;
    }
    mapped_packet(src, dst, sem, len, tag)
}

/// A multi-page virtual transfer. The caller must attest the complete
/// contiguous VA range and guard pages before publication. Keep the
/// original byte_packet contract for all other clients.
#[cfg_attr(not(any(test, gcl_hardware)), allow(dead_code))]
pub(crate) fn mapped_packet(
    src: u64,
    dst: u64,
    sem: u64,
    len: u32,
    tag: u32,
) -> Option<[u32; DWORDS]> {
    if !(1..=65536).contains(&len) || sem & 3 != 0 {
        return None;
    }
    let end = 1u64 << 40;
    let n = u64::from(len);
    if src > end - n
        || dst > end - n
        || sem > end - 4
        || src.abs_diff(dst) < n
        || (src < sem + 4 && sem < src + n)
        || (dst < sem + 4 && sem < dst + n)
    {
        return None;
    }
    Some([
        method(0, 1),
        CLASS,
        method(0x400, 4),
        (src >> 32) as u32,
        src as u32,
        (dst >> 32) as u32,
        dst as u32,
        method(0x418, 1),
        len,
        method(0x300, 1),
        2 | 4 | (1 << 7) | (1 << 8),
        method(0x240, 3),
        (sem >> 32) as u32,
        sem as u32,
        tag,
        method(0x300, 1),
        4 | 8,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mapped_spans_keep_the_one_page_interface_and_check_full_ranges() {
        assert!(byte_packet(0, 65536, 131072, 4097, 1).is_none());
        assert!(mapped_packet(0, 65536, 131072, 65536, 1).is_some());
        assert!(mapped_packet(0, 65536, 131072, 65537, 1).is_none());
        assert!(mapped_packet(1, 65536, 131072, 65536, 1).is_none());
        assert!(mapped_packet(0, 65536, 131068, 65536, 1).is_none());
        assert!(mapped_packet(0, (1 << 40) - 65535, 65536, 65536, 1).is_none());
    }
    #[test]
    fn packet_bounds_and_aliasing() {
        assert!(packet(0, 4096, 8192, 4096, 0).is_some());
        for (src, dst, sem, len) in [
            (0, 4096, 8192, 0),
            (0, 4096, 8192, 4097),
            (0, 4096, 8192, 6),
            (1, 4096, 8192, 16),
            (0, 4096, 4098, 16),
            (0, 4096, 4108, 16),
            (0, 4096, 12, 16),
            (0, 12, 8192, 16),
            ((1 << 40) - 12, 4096, 8192, 16),
            (0, u64::MAX - 3, 8192, 16),
            (0, 4096, 1 << 40, 16),
        ] {
            assert!(packet(src, dst, sem, len, 1).is_none());
        }
    }

    #[test]
    fn byte_transfers_preserve_exact_addresses_lengths_and_aligned_packets() {
        let end = 1u64 << 40;
        for len in [1, 2, 3, 4, 5, 4095, 4096] {
            let src = (1u64 << 36) + 3;
            let dst = end - u64::from(len);
            let p = byte_packet(src, dst, 0, len, u32::MAX).unwrap();
            assert_eq!(&p[3..7], &[16, 3, 255, dst as u32]);
            assert_eq!(p[8], len);
            assert_eq!(&p[12..15], &[0, 0, u32::MAX]);
            assert!(packet(src, dst, 0, len, u32::MAX).is_none());
        }
        for len in (4..=4096).step_by(4) {
            let strict = packet(0, 4096, end - 4, len, 9).unwrap();
            assert_eq!(byte_packet(0, 4096, end - 4, len, 9), Some(strict));
        }
    }

    #[test]
    fn entire_release_word_and_both_byte_spans_must_be_disjoint_and_in_range() {
        let end = 1u64 << 40;
        for inside in 8..12 {
            assert!(byte_packet(inside, 16, 8, 1, 1).is_none());
            assert!(byte_packet(16, inside, 8, 1, 1).is_none());
        }
        assert!(byte_packet(5, 12, 8, 3, 0).is_some());
        assert!(byte_packet(9, 12, 4, 3, 0).is_some());
        assert!(byte_packet(9, 11, 4, 3, 0).is_none());
        for (src, dst, sem, len) in [
            (0, 1, 8, 0),
            (0, 8192, 16384, 4097),
            (1, 8, 13, 1),
            (7, 16, 8, 2),
            (16, 7, 8, 2),
            (end - 1, 16, 8, 2),
            (16, end - 1, 8, 2),
            (0, 1, end, 1),
            (0, 1, u64::MAX - 3, 1),
            (u64::MAX, 1, 8, 1),
        ] {
            assert!(byte_packet(src, dst, sem, len, 0).is_none());
        }
    }
}
