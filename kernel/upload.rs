//! Lab ABI v1. All fields are fixed-width little-endian u64. The payload
//! is exactly one 32x32 BGRA image per page. No addresses or native handles
//! cross this interface. The same definitions build into the Linux module
//! and a standalone userspace client.
pub const UPLOAD: u64 = u64::from_le_bytes(*b"GCL1PUT\0");
pub const RECEIPT: u64 = u64::from_le_bytes(*b"GCL1ACK\0");
pub const PAGE_BYTES: usize = 4096;
pub const MAX_PAGES: usize = 8;
pub const REQUEST_BYTES: usize = 32;
pub const REPLY_BYTES: usize = 64;
pub const START_HASH: u64 = 0xcbf29ce484222325;

pub fn hash(mut state: u64, data: &[u8]) -> u64 {
    for &byte in data {
        state = (state ^ u64::from(byte)).wrapping_mul(0x100000001b3);
    }
    state
}

#[derive(Debug, PartialEq, Eq)]
pub struct Upload {
    pub id: u64,
    pub pages: usize,
    pub first: u64,
    pub last: u64,
}

impl Upload {
    pub fn parse(header: [u64; 4], len: usize, previous: u64, fence: u64) -> Option<Self> {
        let [tag, id, count, flags] = header.map(u64::from_le);
        if tag != UPLOAD || id <= previous || flags != 0 || !(1..=MAX_PAGES as u64).contains(&count)
        {
            return None;
        }
        let pages = count as usize;
        if len != REQUEST_BYTES + pages * PAGE_BYTES {
            return None;
        }
        let last = fence.checked_add(count * 5)?;
        Some(Self {
            id,
            pages,
            first: fence + 1,
            last,
        })
    }

    pub fn receipt(&self, checksum: u64, immediate: bool) -> [u64; 8] {
        let n = self.pages as u64;
        [
            RECEIPT,
            self.id,
            n,
            self.first,
            self.last,
            checksum,
            5 * n,
            if immediate { 5 * n } else { 5 },
        ]
        .map(u64::to_le)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_framing_sequences_and_fence_limits() {
        assert_eq!(size_of::<[u64; 4]>(), REQUEST_BYTES);
        assert_eq!(size_of::<[u64; 8]>(), REPLY_BYTES);
        for n in 1..=MAX_PAGES {
            let h = [UPLOAD, 19, n as u64, 0].map(u64::to_le);
            let len = REQUEST_BYTES + n * PAGE_BYTES;
            let last = u64::MAX - 5 * n as u64;
            let item = Upload::parse(h, len, 18, last).unwrap();
            assert_eq!(item.first, last + 1);
            assert_eq!(item.last, u64::MAX);
            assert_eq!(item.receipt(8, false).map(u64::from_le)[7], 5);
            assert_eq!(item.receipt(8, true).map(u64::from_le)[7], 5 * n as u64);
            for bad in [0, len - 1, len + 1, usize::MAX] {
                assert!(Upload::parse(h, bad, 18, last).is_none());
            }
            for prev in [19, 20, u64::MAX] {
                assert!(Upload::parse(h, len, prev, 0).is_none());
            }
            assert!(Upload::parse(h, len, 18, last + 1).is_none());
        }
        for bad in [
            [0, 7, 1, 0],
            [UPLOAD, 0, 1, 0],
            [UPLOAD, 7, 0, 0],
            [UPLOAD, 7, 9, 0],
            [UPLOAD, 7, u64::MAX, 0],
            [UPLOAD, 7, 1, 1],
        ] {
            assert!(Upload::parse(bad.map(u64::to_le), REQUEST_BYTES + PAGE_BYTES, 0, 1).is_none());
        }
        assert_eq!(hash(START_HASH, b"hello"), 0xa430d84680aabd0b);
    }
}
