// SPDX-License-Identifier: GPL-2.0-only
//! Unpublished GA102 SYS -> VRAM first-copy plan, using a single R535
//! static-info snapshot. No RM allocations, MMIO, table publication or DMA.
//! Each invocation reconstructs a temporary arena. Its PA is diagnostic only.
use crate::{
    channel_stage,
    ga10x::gcl_ga10x_chip,
    nv_mmu::{self as mmu, Access, Aperture},
    vram::{Arena, PAGE, Range, Slot},
};

type Result<T> = core::result::Result<T, i32>;
const INVALID: i32 = -22;
const BAD_IMAGE: i32 = -84;
const STALE: i32 = -116;
const UNSUPPORTED: i32 = -95;
const REGIONS: usize = 16; // R535 wire limit per device, not a GPU limit
const LOW_GUARD: u64 = 1 << 20;
type Config = [u64; 12];
type Ranges = [[u64; 2]; REGIONS];
type Report = [u64; 16];
type Leaf = [u64; PAGE as usize / 8];
type Channel = [Leaf; channel_stage::PAGES];
const _: () = assert!(mmu::PAGE == PAGE && channel_stage::PAGES == 11);

// Ranges have already been filtered, clipped and rounded inward by
// gsp_static::decode_into. Reject a bad export instead of silently clipping
// a second time. Arena checks overlaps before subtracting reservations.
#[inline(never)]
fn placement(cfg: &Config, ranges: &Ranges) -> Result<(u64, u64, u64)> {
    let [_, _, _, device, epoch, owner, cutoff, count, ..] = *cfg;
    if !(1..=1 << 32).contains(&device)
        || epoch == 0
        || owner == 0
        || cutoff == 0
        || cutoff > 1 << 37
        || !cutoff.is_multiple_of(PAGE)
        || !(1..=REGIONS as u64).contains(&count)
    {
        return Err(INVALID);
    }
    let mut entries = [Range::default(); REGIONS];
    let entries = entries.get_mut(..count as usize).ok_or(INVALID)?;
    for (out, &[start, end]) in entries.iter_mut().zip(ranges) {
        if start >= end || end > cutoff || !(start | end).is_multiple_of(PAGE) {
            return Err(INVALID);
        }
        *out = Range { start, end };
    }
    if ranges.iter().skip(entries.len()).any(|&r| r != [0, 0]) {
        return Err(INVALID);
    }

    // One descriptor per advertised run, one extra for a single page
    // split at the start. Leave low VRAM untouched even if advertised.
    let mut slots = [Slot::EMPTY; REGIONS + 1];
    let reserved = [Range {
        start: 0,
        end: LOW_GUARD,
    }];
    let mut arena = Arena::new(device, epoch, entries, &reserved, &mut slots)?;
    let total = arena.free_bytes();
    let dst = arena.alloc(owner, PAGE, PAGE)?;
    let left = arena.free_bytes();
    let page = arena.pin(owner, dst)?;
    if page.start < LOW_GUARD
        || page.end > cutoff
        || page.start.checked_add(PAGE) != Some(page.end)
        || left.checked_add(PAGE) != Some(total)
    {
        return Err(BAD_IMAGE);
    }
    // This is a private reconstruction. No handle survives this call.
    arena.unpin(owner, dst)?;
    arena.free(owner, dst)?;
    if arena.free_bytes() != total {
        return Err(BAD_IMAGE);
    }
    Ok((total, left, page.start))
}

fn plan(cfg: &Config, ranges: &Ranges, channel: &Channel) -> Result<(Report, usize)> {
    let [
        vendor,
        device,
        class,
        key,
        epoch,
        owner,
        cutoff,
        count,
        dma,
        mask,
        slot,
        _,
    ] = *cfg;
    // Read the two 64-bit virtual addresses from C7B5 OFFSET_IN/OUT
    // only after channel_stage verified the whole staged image.
    let push = &channel[6];
    let src = (u64::from_le(push[1]) & !0xffff_ffff) | (u64::from_le(push[2]) & 0xffff_ffff);
    let dst = (u64::from_le(push[2]) & !0xffff_ffff) | (u64::from_le(push[3]) & 0xffff_ffff);
    let index = mmu::path(dst).ok_or(BAD_IMAGE)?[4];
    let old = *channel[4].get(index).ok_or(BAD_IMAGE)?;
    if !(src | dst).is_multiple_of(PAGE)
        || mmu::decode_pte(u64::from_le(old))
            != Some((dma + 9 * PAGE, Aperture::Sys, Access::ReadWrite, false))
    {
        return Err(BAD_IMAGE);
    }
    let (total, left, pa) = placement(cfg, ranges)?;
    // Match the local VRAM wire profile in direct/live.rs. Only SYS is VOL.
    let pte = mmu::pte(pa, Aperture::Vram, Access::ReadWrite, true).ok_or(BAD_IMAGE)?;
    if mmu::decode_pte(pte) != Some((pa, Aperture::Vram, Access::ReadWrite, true)) {
        return Err(BAD_IMAGE);
    }
    let profile = vendor | device << 16 | class << 32;
    Ok((
        [
            total, left, pa, src, dst, pte, count, 0, key, epoch, owner, profile, cutoff, dma,
            mask, slot,
        ],
        index,
    ))
}

fn detached(
    cfg: &Config,
    ranges: &Ranges,
    channel: &Channel,
    leaf: &mut Leaf,
    report: &mut Report,
) -> Result<()> {
    let (expected, index) = plan(cfg, ranges, channel)?;
    let value = |i: usize, original: u64| {
        if i == index {
            expected[5].to_le()
        } else {
            original
        }
    };
    if cfg[11] == 1 {
        for (i, (out, &original)) in leaf.iter_mut().zip(&channel[4]).enumerate() {
            *out = value(i, original);
        }
        *report = expected;
    } else {
        // A DMA address or even every PTE can recur on a different device.
        // Compare the host-side binding as well as every wire word.
        if report.iter().zip(&expected).any(|(a, b)| a != b) {
            return Err(STALE);
        }
        for (i, (&actual, &original)) in leaf.iter().zip(&channel[4]).enumerate() {
            if actual != value(i, original) {
                return Err(BAD_IMAGE);
            }
        }
    }
    Ok(())
}

fn disjoint(spans: [(usize, usize); 5]) -> bool {
    for (i, &(base, len)) in spans.iter().enumerate() {
        let Some(end) = base.checked_add(len) else {
            return false;
        };
        if base == 0 || !base.is_multiple_of(align_of::<u64>()) {
            return false;
        }
        for &(other, size) in spans.iter().take(i) {
            // Previous spans have already passed checked_add.
            if other < end && base < other + size {
                return false;
            }
        }
    }
    true
}

/// cfg[12] = vendor, device, class, 1 + packed domain:bus:devfn, epoch,
/// owner, first_reserved, range count, channel DMA, DMA mask, slot, prepare.
/// prepare=1 builds an unpublished leaf and its inseparable host report.
/// prepare=0 verifies both without mutation. No operation publishes them.
///
/// # Safety
/// Caller provides initialized, exclusive, disjoint, u64-aligned buffers
/// of 12, 32, 11*512, 512 and 16 qwords respectively. Keep the validated
/// GSP snapshot, generation and ownership fixed and the channel CPU-only.
/// Never reuse a generation after loss of the device or its configuration.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_mmu_live(
    cfg: *const u64,
    ranges: *const u64,
    channel: *mut u8,
    leaf: *mut u64,
    report: *mut u64,
) -> i32 {
    if !disjoint([
        (cfg.addr(), size_of::<Config>()),
        (ranges.addr(), size_of::<Ranges>()),
        (channel.addr(), size_of::<Channel>()),
        (leaf.addr(), size_of::<Leaf>()),
        (report.addr(), size_of::<Report>()),
    ]) {
        return INVALID;
    }
    // SAFETY: disjoint buffers, caller's initialization and ownership contract.
    let cfg = unsafe { &*cfg.cast::<Config>() };
    let (Ok(v), Ok(d), Ok(c), Ok(slot)) = (
        u16::try_from(cfg[0]),
        u16::try_from(cfg[1]),
        u32::try_from(cfg[2]),
        u32::try_from(cfg[10]),
    ) else {
        return INVALID;
    };
    if gcl_ga10x_chip(v, d, c) != 102 || cfg[11] > 1 {
        return UNSUPPORTED;
    }
    // SAFETY: exclusively held. Verify mode never modifies the channel.
    let rc = unsafe {
        channel_stage::gcl_channel_stage(channel, size_of::<Channel>(), cfg[8], cfg[9], slot, 0)
    };
    if rc != 0 {
        return rc;
    }
    // SAFETY: the staging borrow has ended. All extents are disjoint.
    unsafe {
        detached(
            cfg,
            &*ranges.cast::<Ranges>(),
            &*channel.cast::<Channel>(),
            &mut *leaf.cast::<Leaf>(),
            &mut *report.cast::<Report>(),
        )
    }
    .map_or_else(|e| e, |()| 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    const DMA: u64 = 0x4321_0000_0000;
    const BASE: u64 = 0x5_0000_0000;
    const CUT: u64 = BASE + 24 * PAGE;

    struct Test {
        cfg: Config,
        ranges: Ranges,
        ch: Box<Channel>,
        leaf: Leaf,
        report: Report,
    }

    impl Test {
        fn new() -> Self {
            let mut t = Self {
                cfg: [
                    0x10de,
                    0x2206,
                    0x030200,
                    0x1234_5a01,
                    7,
                    9,
                    CUT,
                    2,
                    DMA,
                    (1 << 47) - 1,
                    31,
                    1,
                ],
                ranges: [[0; 2]; REGIONS],
                ch: Box::new([[0; 512]; 11]),
                leaf: [0x55; 512],
                report: [0xaa; 16],
            };
            t.ranges[0] = [BASE + 20 * PAGE, CUT];
            t.ranges[1] = [BASE, BASE + 3 * PAGE];
            assert_eq!(
                unsafe {
                    channel_stage::gcl_channel_stage(
                        t.ch.as_mut_ptr().cast(),
                        size_of::<Channel>(),
                        DMA,
                        t.cfg[9],
                        31,
                        1,
                    )
                },
                0
            );
            t
        }

        fn run(&mut self) -> i32 {
            unsafe {
                gcl_mmu_live(
                    self.cfg.as_ptr(),
                    self.ranges.as_ptr().cast(),
                    self.ch.as_mut_ptr().cast(),
                    self.leaf.as_mut_ptr(),
                    self.report.as_mut_ptr(),
                )
            }
        }

        fn reject(&mut self, rc: i32) {
            let old = (self.leaf, self.report);
            assert_eq!(self.run(), rc);
            assert_eq!(old, (self.leaf, self.report));
        }
    }

    #[test]
    fn only_destination_changes_and_every_other_word_remains_private() {
        let mut t = Test::new();
        let original = t.ch.clone();
        assert_eq!(t.run(), 0);
        let wire = 0x0600_0000_0000_0081 | (BASE >> 4);
        assert_eq!(
            t.report,
            [
                7 * PAGE,
                6 * PAGE,
                BASE,
                0x80_4020_7000,
                0x80_4020_9000,
                wire,
                2,
                0,
                t.cfg[3],
                7,
                9,
                0x0003_0200_2206_10de,
                CUT,
                DMA,
                (1 << 47) - 1,
                31,
            ]
        );
        let mut expected = original[4];
        expected[9] = wire.to_le();
        assert_eq!(t.leaf, expected);
        t.cfg[11] = 0;
        assert_eq!(t.run(), 0);
        for i in 0..512 {
            t.leaf[i] ^= 1;
            t.reject(BAD_IMAGE);
            t.leaf[i] ^= 1;
        }
        // Explicitly reject a SYS alias or a native peer-aperture entry.
        for raw in [original[4][9], (wire | 2).to_le()] {
            t.leaf[9] = raw;
            t.reject(BAD_IMAGE);
        }
        assert_eq!(t.ch, original);
    }

    #[test]
    fn report_binds_bdf_epoch_owner_and_prevents_replaying_identical_iovas() {
        let mut t = Test::new();
        assert_eq!(t.run(), 0);
        t.cfg[11] = 0;
        for i in 0..16 {
            t.report[i] ^= 1;
            t.reject(STALE);
            t.report[i] ^= 1;
        }
        for (i, v) in [
            (1, 0x2204),
            (2, 0x030000),
            (3, 0x5a01),
            (4, 8),
            (5, 8),
            (6, CUT + PAGE),
        ] {
            let old = t.cfg[i];
            t.cfg[i] = v;
            t.reject(STALE);
            t.cfg[i] = old;
        }
        // The channel, PA and complete leaf may coincide across devices.
        for domain in 0..65 {
            t.cfg[3] = 1 + (domain << 16);
            t.reject(STALE);
            t.cfg[11] = 1;
            assert_eq!(t.run(), 0);
            t.cfg[11] = 0;
            assert_eq!(t.run(), 0);
        }
    }

    #[test]
    fn lower_guard_holes_full_table_and_last_small_page() {
        let mut t = Test::new();
        t.ranges[0] = [0, LOW_GUARD];
        t.ranges[1] = [CUT - PAGE, CUT];
        assert_eq!(t.run(), 0);
        assert_eq!(t.report[..3], [PAGE, 0, CUT - PAGE]);
        t.ranges[0] = [0, LOW_GUARD + PAGE];
        assert_eq!(t.run(), 0);
        assert_eq!(t.report[..3], [2 * PAGE, PAGE, LOW_GUARD]);
        t.ranges[0] = [0, LOW_GUARD];
        t.ranges[1] = [0, 0];
        t.cfg[7] = 1;
        t.reject(-12);

        t.cfg[7] = 16;
        for (i, entry) in t.ranges.iter_mut().enumerate() {
            let pa = BASE + (15 - i) as u64 * 3 * PAGE;
            *entry = [pa, pa + 2 * PAGE];
        }
        t.cfg[6] = 1 << 37;
        assert_eq!(t.run(), 0);
        assert_eq!(t.report[..3], [32 * PAGE, 31 * PAGE, BASE]);
    }

    #[test]
    fn malformed_exports_and_foreign_profiles_are_rejected_before_publication() {
        let mut t = Test::new();
        for bad in [
            [BASE + 1, CUT],
            [BASE, BASE + PAGE - 1],
            [CUT, CUT + PAGE],
            [CUT, CUT],
            [0, 0],
            [BASE, CUT],
            [CUT, BASE],
            [0, u64::MAX],
        ] {
            t.ranges[1] = bad;
            t.reject(INVALID);
        }
        t.ranges[1] = [BASE, BASE + PAGE];
        for (i, v) in [
            (0, 0x1_10de),
            (1, 0x1_2206),
            (2, 1 << 32),
            (3, 0),
            (3, (1 << 32) + 1),
            (4, 0),
            (5, 0),
            (6, CUT + 1),
            (6, (1 << 37) + PAGE),
            (7, 0),
            (7, 1),
            (7, 17),
            (8, DMA + 1),
            (9, u64::MAX),
            (10, 32),
            (10, (1 << 32) + 31),
        ] {
            let old = t.cfg[i];
            t.cfg[i] = v;
            t.reject(INVALID);
            t.cfg[i] = old;
        }
        for (i, v) in [
            (0, 0x1002),
            (0, 0x8086),
            (1, 0x2482),
            (2, 0x040300),
            (11, 2),
        ] {
            let old = t.cfg[i];
            t.cfg[i] = v;
            t.reject(UNSUPPORTED);
            t.cfg[i] = old;
        }
        for (page, word) in [
            (0, 0),
            (4, 7),
            (4, 8),
            (5, 0),
            (6, 2),
            (7, 0),
            (8, 511),
            (9, 17),
            (10, 0),
        ] {
            t.ch[page][word] ^= 1;
            t.reject(BAD_IMAGE);
            t.ch[page][word] ^= 1;
        }
    }

    #[test]
    fn ffi_rejects_partial_overlap_unaligned_and_wrapping_buffers() {
        let mut t = Test::new();
        let ch = t.ch.as_mut_ptr().cast::<u8>();
        for leaf in [
            ch.cast::<u64>().wrapping_add(11 * 512 - 1),
            t.report.as_mut_ptr().wrapping_add(15),
            core::ptr::null_mut(),
            core::ptr::without_provenance_mut(usize::MAX - 7),
            t.leaf.as_mut_ptr().cast::<u8>().wrapping_add(1).cast(),
        ] {
            assert_eq!(
                unsafe {
                    gcl_mmu_live(
                        t.cfg.as_ptr(),
                        t.ranges.as_ptr().cast(),
                        ch,
                        leaf,
                        t.report.as_mut_ptr(),
                    )
                },
                INVALID
            );
        }
    }
}
