// SPDX-License-Identifier: GPL-2.0-only
//! R535.113.01 GspStaticConfigInfo, x86-64. All offsets are relative to
//! the payload after the RPC header. Never cast incoming bytes to structs.
use super::cold::Platform;

pub(super) const GET: u32 = 65;
pub(super) const BYTES: usize = 2168;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Info {
    pub gpc_mask: u32,
    pub tpcs: u32,
    pub regions: u32,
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

/// Strict discrete GPU lab profile. Never infer memory from gaps or from a
/// BAR size. Reject overlapping ranges even when the table is not sorted.
/// Only accept whole regions without restrictions and cap at the WPR plan.
pub(super) fn decode(data: &[u8], platform: Platform) -> Option<Info> {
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
    let regions = word(data, 840)?;
    if gpc_mask == 0 || !(1..=16).contains(&regions) {
        return None;
    }
    let mut candidate_bytes = 0u64;
    for i in 0..regions as usize {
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
            && *flags.last()? == 0
            && data.get(off + 31..off + 48)?.iter().all(|&v| v == 0)
        {
            let len = end.min(platform.first_reserved).saturating_sub(start);
            candidate_bytes = candidate_bytes.checked_add(len)?;
        }
    }
    Some(Info {
        gpc_mask,
        tpcs,
        regions,
        candidate_bytes,
        bar_pde: [wide(data, 2088)?, wide(data, 2096)?],
        handles: [word(data, 2152)?, word(data, 2156)?, word(data, 2160)?],
    })
}
