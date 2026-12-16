// SPDX-License-Identifier: GPL-2.0-only
//! Admission of shared V5 page leases under one device's queue mutex.
//! The kernel compares pinned TGID identities. Rust only sees slot masks.
use super::{DEPTH, EIO, ENOSPC};

const EDQUOT: i32 = -122;
const EINVAL: i32 = -22;
const VALID: u64 = (1 << DEPTH) - 1;

/// Return an available one-based lease, never commit it here. The caller
/// holds the device mutex until greeting validation and publication finish.
/// A zero process limit disables accounting. Zero capacity means all slots.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_quota_pick(
    occupied: u64,
    charged: u64,
    caller: u64,
    limit: u32,
    capacity: u32,
) -> i32 {
    if limit > DEPTH as u32 || capacity > DEPTH as u32 {
        return EINVAL;
    }
    let capacity = if capacity == 0 {
        DEPTH as u32
    } else {
        capacity
    };
    let expected = if limit == 0 { 0 } else { occupied };
    if occupied & !VALID != 0 || charged != expected || caller & !charged != 0 {
        return EIO;
    }
    if limit != 0 && caller.count_ones() >= limit {
        return EDQUOT;
    }
    if occupied.count_ones() >= capacity {
        return ENOSPC;
    }
    (VALID & !occupied).trailing_zeros() as i32 + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_devices_and_reuse_after_last_reference() {
        let pick = |held, mine| gcl_quota_pick(held, held, mine, 2, 3);
        assert_eq!(pick(3, 3), EDQUOT);
        assert_eq!(pick(0, 0), 1); // Same process, another PCI queue.
        assert_eq!(pick(3, 0), 3);
        assert_eq!(pick(7, 4), ENOSPC);
        assert_eq!(pick(7, 3), EDQUOT);
        assert_eq!(pick(5, 4), 2);
        assert_eq!(gcl_quota_pick(1, 0, 0, 0, 1), ENOSPC);
    }

    #[test]
    fn reject_bad_parameters_and_inconsistent_accounting() {
        assert_eq!(gcl_quota_pick(0, 0, 0, 9, 0), EINVAL);
        assert_eq!(gcl_quota_pick(0, 0, 0, 0, 9), EINVAL);
        for (mask, billed, mine, limit) in [
            (1, 0, 0, 1),
            (1, 1, 2, 1),
            (1, 1, 1, 0),
            (256, 256, 0, 1),
            (0, 1, 1, 1),
        ] {
            assert_eq!(gcl_quota_pick(mask, billed, mine, limit, 0), EIO);
        }
    }

    #[test]
    fn all_slot_assignments_preserve_foreign_pages_and_legacy_first_fit() {
        // Each page may be free, owned by this TGID or owned by another.
        for mut state in 0..3u32.pow(DEPTH as u32) {
            let (mut used, mut own, mut count, mut occupied) = (0, 0, 0, 0);
            let mut first = ENOSPC;
            for i in 0..DEPTH {
                let owner = state % 3;
                state /= 3;
                if owner == 0 {
                    if first == ENOSPC {
                        first = i as i32 + 1;
                    }
                    continue;
                }
                used |= 1 << i;
                occupied += 1;
                if owner == 1 {
                    own |= 1 << i;
                    count += 1;
                }
            }
            assert_eq!(gcl_quota_pick(used, 0, 0, 0, 0), first);
            for limit in 1..=DEPTH as u32 {
                for capacity in 1..=DEPTH as u32 {
                    let expected = if count >= limit {
                        EDQUOT
                    } else if occupied >= capacity {
                        ENOSPC
                    } else {
                        first
                    };
                    assert_eq!(gcl_quota_pick(used, used, own, limit, capacity), expected);
                }
            }
        }
    }
}
