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
    if !(4..=4096).contains(&len) || (src | dst | sem | u64::from(len)) & 3 != 0 {
        return None;
    }
    let end = 1u64 << 40;
    let n = u64::from(len);
    if src > end - n
        || dst > end - n
        || sem > end - 4
        || src.abs_diff(dst) < n
        || (src..src + n).contains(&sem)
        || (dst..dst + n).contains(&sem)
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
}
