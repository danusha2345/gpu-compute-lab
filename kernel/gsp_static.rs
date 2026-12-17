// SPDX-License-Identifier: GPL-2.0-only
//! R535.113.01 GspStaticConfigInfo, x86-64. All offsets are relative to
//! the payload after the RPC header. Never cast incoming bytes to structs.
use super::cold::Platform;
use crate::vram::{PAGE, Range};

pub(super) const GET: u32 = 65;
pub(super) const BYTES: usize = 2168;
pub(super) const MAX_REGIONS: usize = 16;
const _: () = assert!(MAX_REGIONS <= u16::BITS as usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Info {
    pub gpc_mask: u32,
    pub tpcs: u32,
    pub regions: u32,
    /// Number of nonempty page ranges in the caller's output buffer.
    pub usable: usize,
    /// Conservative upper bound, before allocator granularity or driver use.
    pub candidate_bytes: u64,
    pub bar_pde: [u64; 2],
    pub handles: [u32; 3],
}

fn word(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*data.get(offset..)?.first_chunk()?))
}

fn wide(data: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_le_bytes(*data.get(offset..)?.first_chunk()?))
}

fn bounds(data: &[u8], i: usize) -> Option<(u64, u64)> {
    let offset = 848 + i * 48;
    let start = wide(data, offset)?;
    let end = wide(data, offset + 8)?.checked_add(1)?;
    (start < end).then_some((start, end))
}

// Called only for validated unrestricted regions. A start that cannot be
// rounded up in u64 cannot contain even one whole page before the limit.
fn pages(data: &[u8], i: usize, cutoff: u64) -> Option<Range> {
    let (start, end) = bounds(data, i)?;
    let start = start.checked_next_multiple_of(PAGE)?;
    let end = end.min(cutoff) & !(PAGE - 1);
    (start < end).then_some(Range { start, end })
}

#[cfg(test)]
pub(super) fn decode(data: &[u8], platform: Platform) -> Option<Info> {
    decode_into(data, platform, &mut [Range::default(); MAX_REGIONS])
}

/// Strict discrete GPU lab profile. Check overlaps against the original
/// inclusive firmware limits, even for excluded regions. Preserve wire order
/// and never let pieces of different regions combine into one page.
#[cfg(test)]
pub(super) fn decode_into(
    data: &[u8],
    platform: Platform,
    regions: &mut [Range; MAX_REGIONS],
) -> Option<Info> {
    decode_profile(data, platform, regions, false)
}

pub(super) fn decode_profile(
    data: &[u8],
    platform: Platform,
    regions: &mut [Range; MAX_REGIONS],
    firmware: bool,
) -> Option<Info> {
    if data.len() != BYTES || wide(data, 1752)? != platform.fb {
        return None;
    }
    let gpc_mask = word(data, 292)?;
    let mut active = gpc_mask;
    let mut tpcs = 0;
    while active != 0 {
        let id = active.trailing_zeros() as usize;
        let mask = word(data, 300 + id * 8)?;
        if mask == 0 {
            return None;
        }
        tpcs += mask.count_ones();
        active &= active - 1;
    }
    let count = word(data, 840)? as usize;
    if gpc_mask == 0 || !(1..=MAX_REGIONS).contains(&count) {
        return None;
    }
    let mut eligible = 0u16;
    let mut candidate_bytes = 0u64;
    for i in 0..count {
        let (start, end) = bounds(data, i)?;
        if end > platform.fb {
            return None;
        }
        for j in 0..i {
            let (other, stop) = bounds(data, j)?;
            if start < stop && other < end {
                return None;
            }
        }
        let off = 848 + i * 48;
        let flags = data.get(off + 28..off + 31)?;
        if flags.iter().any(|&v| v > 1) {
            return None;
        }
        if wide(data, off + 16)? == 0
            // r535_gsp_get_static_info_fb only exports compressed + ISO
            // regions. Keep the synthetic linear-memory profile separate.
            && (!firmware || flags.starts_with(&[1, 1]))
            && *flags.last()? == 0
            && data.get(off + 31..off + 48)?.iter().all(|&v| v == 0)
        {
            let len = end.min(platform.first_reserved).saturating_sub(start);
            candidate_bytes = candidate_bytes.checked_add(len)?;
            eligible |= 1 << i;
        }
    }
    let mut info = Info {
        gpc_mask,
        tpcs,
        regions: count as u32,
        usable: 0,
        candidate_bytes,
        bar_pde: [wide(data, 2088)?, wide(data, 2096)?],
        handles: [word(data, 2152)?, word(data, 2156)?, word(data, 2160)?],
    };

    // Only now may we overwrite the caller's previous snapshot. Re-read the
    // immutable table, retaining just a bit per region on the kernel stack.
    let usable = (0..count)
        .filter(|&i| eligible & (1 << i) != 0)
        .filter_map(|i| pages(data, i, platform.first_reserved));
    regions.fill(Range::default());
    for (dst, range) in regions.iter_mut().zip(usable) {
        *dst = range;
        info.usable += 1;
    }
    Some(info)
}

// Decode only boolean causes after a rejected, integrity-checked reply.
// Keep firmware addresses, sizes and specific blacklist entries private.
#[cfg(any(test, gcl_hardware))]
#[cold]
pub(super) fn failure_flags(data: &[u8], fb: u64) -> u32 {
    let mut bits = 0;
    if wide(data, 1752) != Some(fb) {
        bits |= 1 << 20;
    }
    let active = word(data, 292).unwrap_or(0);
    if active == 0
        || (0..32).any(|i| active & (1 << i) != 0 && word(data, 300 + i * 8).unwrap_or(0) == 0)
    {
        bits |= 1 << 21;
    }
    let count = word(data, 840).unwrap_or(0) as usize;
    if !(1..=MAX_REGIONS).contains(&count) {
        return bits | (1 << 22);
    }
    for i in 0..count {
        if let Some((lo, hi)) = bounds(data, i) {
            if hi > fb {
                bits |= 1 << 22;
            }
            if (0..i).any(|j| bounds(data, j).is_some_and(|(a, b)| a < hi && lo < b)) {
                bits |= 1 << 23;
            }
        } else {
            bits |= 1 << 22;
        }
        let f = 848 + i * 48 + 28;
        if data.get(f..f + 3).is_none_or(|v| v.iter().any(|&v| v > 1)) {
            bits |= 1 << 24;
        }
    }
    bits
}

#[cfg(test)]
mod tests {
    use super::super::system::System;
    use super::*;

    const BASE: u64 = 1 << 33;
    const P: u64 = 4096;
    const OLD: Range = Range { start: 0, end: P };

    fn platform() -> Platform {
        Platform {
            system: System {
                bar0: 0xf000_0000,
                bar1: 0x10_0000_0000,
                bar3: 0x20_0000_0000,
                bdf: 0x100,
                max_user_va: 0x7fff_ffff_f000,
            },
            fb: 24 << 30,
            first_reserved: BASE + 10 * P,
        }
    }

    fn table(p: Platform, ranges: &[(u64, u64)]) -> [u8; BYTES] {
        let mut data = [0; BYTES];
        data[292] = 1;
        data[300] = 3;
        data[840] = ranges.len() as u8;
        data[1752..1760].copy_from_slice(&p.fb.to_le_bytes());
        for (i, &(start, end)) in ranges.iter().enumerate() {
            let off = 848 + i * 48;
            data[off..off + 8].copy_from_slice(&start.to_le_bytes());
            data[off + 8..off + 16].copy_from_slice(&(end - 1).to_le_bytes());
        }
        data
    }

    fn span(first: u64, last: u64) -> Range {
        Range {
            start: BASE + first * P,
            end: BASE + last * P,
        }
    }

    #[test]
    fn clips_then_rounds_inward_per_region_without_bridging_gaps() {
        let p = platform();
        let data = table(
            p,
            &[
                (BASE + 7 * P + 5, BASE + 11 * P),
                (BASE + P, BASE + P + 512),
                (BASE + P + 512, BASE + 2 * P),
                (BASE + 2 * P, BASE + 4 * P + 10),
                (BASE + 5 * P, BASE + 6 * P),
                (BASE + 6 * P, BASE + 7 * P),
                (BASE + 12 * P, BASE + 13 * P),
            ],
        );
        let mut output = [OLD; MAX_REGIONS];
        let info = decode_into(&data, p, &mut output).unwrap();
        assert_eq!(info.regions, 7);
        assert_eq!(info.candidate_bytes, 8 * P + 5);
        assert_eq!(info.usable, 4);
        assert_eq!(
            &output[..4],
            &[span(8, 10), span(2, 4), span(5, 6), span(6, 7)]
        );
        assert_eq!(output[4..], [Range::default(); 12]);
        assert_eq!(decode(&data, p), Some(info));
    }

    #[test]
    fn all_sixteen_slots_then_restricted_regions_then_empty() {
        let mut p = platform();
        p.first_reserved = BASE + 16 * P;
        let input: [_; 16] = core::array::from_fn(|i| {
            let start = BASE + (15 - i) as u64 * P;
            (start, start + P)
        });
        let mut data = table(p, &input);
        let mut output = [OLD; MAX_REGIONS];
        let all = decode_into(&data, p, &mut output).unwrap();
        assert_eq!(all.usable, 16);
        assert_eq!(output, input.map(|(start, end)| Range { start, end }));

        data[848 + 23] = 1; // high byte of reserved
        data[848 + 48 + 30] = 1; // protected
        data[848 + 2 * 48 + 31] = 1; // first byte of blacklist
        data[1615] = 1; // last byte of blacklist, slot 15
        let few = decode_into(&data, p, &mut output).unwrap();
        assert_eq!(few.usable, 12);
        assert_eq!(few.candidate_bytes, 12 * P);
        assert_eq!(output[0], span(12, 13));
        assert_eq!(output[11], span(1, 2));
        assert_eq!(output[12..], [Range::default(); 4]);

        p.first_reserved = BASE;
        let none = decode_into(&data, p, &mut output).unwrap();
        assert_eq!((none.usable, none.candidate_bytes), (0, 0));
        assert_eq!(output, [Range::default(); 16]);
    }

    #[test]
    fn late_errors_leave_every_output_slot_unchanged() {
        let p = platform();
        let mut data = table(p, &[(0, 2 * P), (2 * P, 3 * P), (3 * P, 4 * P)]);
        data[944 + 30] = 1;
        let mut output = [OLD; MAX_REGIONS];
        for (offset, value) in [
            (944, 3 * P - 1), // one-byte overlap even though protected
            (944, 4 * P),
            (952, u64::MAX),
            (952, p.fb),
        ] {
            let mut bad = data;
            bad[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
            assert_eq!(decode_into(&bad, p, &mut output), None);
            assert_eq!(output, [OLD; 16]);
        }
        data[944 + 28] = 2;
        assert_eq!(decode_into(&data, p, &mut output), None);
        assert_eq!(decode_into(&data[..BYTES - 1], p, &mut output), None);
        assert_eq!(output, [OLD; 16]);
    }

    #[test]
    fn rounding_a_high_partial_page_never_wraps_to_zero() {
        let mut p = platform();
        p.fb = u64::MAX;
        p.first_reserved = u64::MAX - 16;
        let data = table(p, &[(u64::MAX - 100, u64::MAX)]);
        let mut output = [OLD; MAX_REGIONS];
        let info = decode_into(&data, p, &mut output).unwrap();
        assert_eq!((info.candidate_bytes, info.usable), (84, 0));
        assert_eq!(output, [Range::default(); 16]);
    }
}
