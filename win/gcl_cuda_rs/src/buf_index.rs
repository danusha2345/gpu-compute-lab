//! Pure `no_std` sorted interval index for O(log N) GPU VA -> buffer slot lookups.
//!
//! Supports multi-GPU setups where different devices may map identical numerical VAs.

pub const MAX_BUF_ENTRIES: usize = 16384;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BufEntry {
    pub va: u64,
    pub end: u64,
    pub slot: u32,
    pub dev: i32,
}

pub struct BufIndex {
    entries: [BufEntry; MAX_BUF_ENTRIES],
    len: usize,
}

impl BufIndex {
    pub const fn new() -> Self {
        Self {
            entries: [BufEntry { va: 0, end: 0, slot: 0, dev: 0 }; MAX_BUF_ENTRIES],
            len: 0,
        }
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn insert(&mut self, slot: u32, dev: i32, va: u64, len_bytes: u64) -> bool {
        if len_bytes == 0 {
            return false;
        }
        let end = va.saturating_add(len_bytes);
        // Remove any stale entry for the same slot first.
        self.remove_slot(slot);
        if self.len >= MAX_BUF_ENTRIES {
            return false;
        }
        let key = (va, dev, slot);
        let pos = self.entries[..self.len]
            .binary_search_by_key(&key, |e| (e.va, e.dev, e.slot))
            .unwrap_or_else(|i| i);
        if pos < self.len {
            self.entries.copy_within(pos..self.len, pos + 1);
        }
        self.entries[pos] = BufEntry { va, end, slot, dev };
        self.len += 1;
        true
    }

    pub fn remove_slot(&mut self, slot: u32) -> bool {
        let mut i = 0;
        while i < self.len {
            if self.entries[i].slot == slot {
                if i + 1 < self.len {
                    self.entries.copy_within(i + 1..self.len, i);
                }
                self.len -= 1;
                return true;
            }
            i += 1;
        }
        false
    }

    /// Looks up the buffer slot containing `va` on `dev` (or any device if `dev < 0`).
    /// Returns `Some((slot, va - entry.va))`.
    pub fn lookup(&self, va: u64, dev: i32) -> Option<(u32, u64)> {
        if self.len == 0 {
            return None;
        }
        // partition_point returns first index with entry.va > va.
        let pp = self.entries[..self.len].partition_point(|e| e.va <= va);
        // Walk backwards from pp - 1 while entries could overlap `va`.
        // Typically 1-2 steps (only >1 when same VA exists on multiple devices).
        let mut i = pp;
        while i > 0 {
            i -= 1;
            let e = self.entries[i];
            if va < e.end {
                if dev < 0 || e.dev == dev {
                    return Some((e.slot, va - e.va));
                }
            } else if i + 1 < pp && self.entries[i + 1].va != e.va {
                // Non-overlapping sorted intervals: once e.end <= va and va moved strictly lower,
                // earlier intervals with smaller va cannot contain va unless nested (rare).
                break;
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_lookup_and_remove() {
        let mut idx = BufIndex::new();
        assert!(idx.insert(5, 0, 0x1000_0000, 0x2000));
        assert!(idx.insert(9, 1, 0x1000_0000, 0x4000)); // same VA on dev 1
        assert!(idx.insert(2, 0, 0x2000_0000, 0x1000));

        assert_eq!(idx.lookup(0x1000_0500, 0), Some((5, 0x500)));
        assert_eq!(idx.lookup(0x1000_0500, 1), Some((9, 0x500)));
        assert_eq!(idx.lookup(0x1000_2500, 0), None);
        assert_eq!(idx.lookup(0x1000_2500, 1), Some((9, 0x2500)));
        assert_eq!(idx.lookup(0x2000_0FFF, -1), Some((2, 0xFFF)));
        assert_eq!(idx.lookup(0x2000_1000, -1), None);

        assert!(idx.remove_slot(5));
        assert_eq!(idx.lookup(0x1000_0500, 0), None);
        assert_eq!(idx.lookup(0x1000_0500, 1), Some((9, 0x500)));
    }
}
