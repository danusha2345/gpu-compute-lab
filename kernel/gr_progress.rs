// SPDX-License-Identifier: GPL-2.0-only
//! A snapshot of GP_GET and RELEASE0 words, taken by the PCI adapter.
//! The GPU may acknowledge entries in any order. Never infer completion
//! of an earlier dispatch from the final slot's release.

#[path = "gr_irq.rs"]
mod irq;

const RING: u32 = 512;
const TAG: u32 = 0x9c31_0086;
const INVALID: i32 = -22;
const BAD: i32 = -74;

fn observe(first: u32, get: u32, bias: u32, releases: &[u32]) -> i32 {
    observe_range(first, get, bias, releases, 519)
}

fn observe_range(first: u32, get: u32, bias: u32, releases: &[u32], jobs: u32) -> i32 {
    let count = releases.len() as u32;
    if !(1..=8).contains(&count)
        || count > jobs
        || first > jobs - count
        || (bias != 0 && (bias > 3 || count != 1 || first != 0))
    {
        return INVALID;
    }
    let distance = get.wrapping_sub(first) & (RING - 1);
    if get >= RING || distance > count {
        return BAD;
    }
    let mut done = distance == count;
    for (i, &v) in releases.iter().enumerate() {
        if v == 0 {
            done = false;
        } else if v != TAG + bias + first + i as u32 {
            return BAD;
        }
    }
    i32::from(done)
}

/// 0 means wait, 1 means acquire DMA visibility and validate the image.
/// Negative errors prohibit reuse or release of any slot in this group.
///
/// # Safety
/// Caller supplies count CPU-owned native-endian snapshot words. Never
/// pass a live DMA mapping through this interface.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gr_progress(
    first: u32,
    count: u32,
    get: u32,
    bias: u32,
    words: *const u32,
) -> i32 {
    if !(1..=8).contains(&count) || words.is_null() || !words.is_aligned() {
        return INVALID;
    }
    // SAFETY: count is bounded and the adapter owns the whole snapshot.
    observe(first, get, bias, unsafe {
        core::slice::from_raw_parts(words, count as usize)
    })
}

/// # Safety
/// Caller provides a copied, CPU-owned snapshot of count initialized words.
/// GET wraps modulo 512, while release tags are absolute within the range.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_gr_range_progress(
    first: u32,
    count: u32,
    get: u32,
    bias: u32,
    words: *const u32,
    jobs: u32,
) -> i32 {
    if !(1..=super::RANGE_LIMIT).contains(&jobs)
        || bias != 0
        || !(1..=8).contains(&count)
        || words.is_null()
        || !words.is_aligned()
    {
        return INVALID;
    }
    // SAFETY: private snapshot with checked length.
    observe_range(
        first,
        get,
        bias,
        unsafe { core::slice::from_raw_parts(words, count as usize) },
        jobs,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(first: u32, get: u32, releases: &[u32]) -> i32 {
        observe(first, get, 0, releases)
    }

    #[test]
    fn program_tags_are_specific_to_a_single_dispatch() {
        for bias in 0..=3 {
            assert_eq!(observe(0, 1, bias, &[TAG + bias]), 1);
            assert_eq!(observe(0, 1, bias, &[TAG + (bias + 1) % 4]), BAD);
            assert_eq!(observe(0, 0, bias, &[TAG + bias]), 0);
        }
        assert_eq!(observe(0, 1, 4, &[TAG + 4]), INVALID);
        assert_eq!(observe(1, 2, 1, &[TAG + 2]), INVALID);
        assert_eq!(observe(0, 2, 1, &[TAG + 1, TAG + 2]), INVALID);
    }

    #[test]
    fn every_subset_and_partial_fetch_before_at_and_after_wrap() {
        for first in [0, 504, 510, 511, 512, 518] {
            for count in 1..=8.min(519 - first) {
                for mask in 0..1u32 << count {
                    let words: [u32; 8] = core::array::from_fn(|i| {
                        if mask & (1 << i) != 0 {
                            TAG + first + i as u32
                        } else {
                            0
                        }
                    });
                    for fetched in 0..=count + 1 {
                        let get = (first + fetched) % RING;
                        let expected = if fetched > count {
                            BAD
                        } else {
                            i32::from(fetched == count && mask == (1 << count) - 1)
                        };
                        assert_eq!(progress(first, get, &words[..count as usize]), expected);
                    }
                }
            }
        }
    }

    #[test]
    fn stale_or_swapped_release_cannot_retire_a_group() {
        let mut words = [0; 7];
        words[6] = TAG + 517;
        assert_eq!(progress(511, 6, &words), 0);
        words[3] = TAG + 2;
        assert_eq!(progress(511, 6, &words), BAD);
        words[3] = TAG + 515;
        assert_eq!(progress(511, 1, &words), BAD);
        assert_eq!(progress(511, 512, &[0; 7]), BAD);
        assert_eq!(progress(511, 510, &[0; 7]), BAD);
        assert_eq!(progress(518, 8, &[0; 2]), INVALID);
        assert_eq!(progress(u32::MAX, 0, &[0]), INVALID);
        assert_eq!(progress(0, 0, &[0; 9]), INVALID);
        assert_eq!(progress(0, 0, &[]), INVALID);
    }

    #[test]
    fn check_range_across_eight_turns() {
        let sample = |first, count, get, bias, jobs| {
            let releases: [u32; 8] = core::array::from_fn(|i| TAG + first + i as u32);
            // SAFETY: complete CPU snapshot.
            unsafe { gcl_gr_range_progress(first, count, get, bias, releases.as_ptr(), jobs) }
        };
        for first in (0..4096).step_by(8) {
            assert_eq!(sample(first, 8, (first + 8) % 512, 0, 4096), 1);
            assert_eq!(sample(first, 8, first % 512, 0, 4096), 0);
        }
        assert_eq!(sample(1024, 7, 7, 0, 1031), 1);
        assert_eq!(sample(1024, 8, 8, 0, 1031), INVALID);
        assert_eq!(sample(0, 8, 8, 0, 1), INVALID);
        assert_eq!(sample(0, 1, 1, 1, 1), INVALID);
        assert_eq!(sample(0, 1, 1, 0, 4097), INVALID);
        assert_eq!(sample(0, 1, 1, 0, 0), INVALID);
    }
}
