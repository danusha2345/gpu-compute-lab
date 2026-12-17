// SPDX-License-Identifier: GPL-2.0-only
//! GA102, R535 external VASpace registration probe. Only the dedicated
//! empty SYS page may be passed to SET_PAGE_DIRECTORY. The existing
//! channel image is a negative control and remains entirely unpublished.
//! In particular the probe has no mappings for commands, USERD, VRAM,
//! firmware, aperture windows, or the page tables themselves.
use crate::{
    channel_stage,
    nv_mmu::{self as mmu, Access, Aperture::Sys, PAGE},
};

// Linux v7.3 nvkm/subdev/mmu/{tu102,vmmtu102,vmmgp100}.c:
// PGD3:2, PGD2:9, PGD1:9, PGD0:8 (dual), SPT:9, byte offset:12.
// Only 4 x 8 bytes of the aligned 4 KiB root are entries.
const ROOT_SHIFT: u32 = 47;
pub(crate) const ENTRIES: u32 = 4;
const VA_END: u64 = (ENTRIES as u64) << ROOT_SHIFT;
// nvkm/subdev/gsp/rm/r535/{vmm.c,nvrm/vmm.h}. NVKM uses VIDMEM.
// This probe explicitly requests APERTURE_SYSMEM_COH and no other flags.
// A refusal by RM must propagate. Never reinterpret the IOVA as local VRAM.
pub(crate) const FLAGS: u32 = 1;
const INVALID: i32 = -22;
const BAD_IMAGE: i32 = -84;
const STALE: i32 = -116;
type Config = [u64; 8];
type Report = [u64; 12];
type Table = [u64; PAGE as usize / 8];
type Channel = [Table; channel_stage::PAGES];
const _: () = assert!(PAGE == 4096 && channel_stage::PAGES == 11 && VA_END == 1 << 49);

// Translate only inside the fixed, verified SYS image. Never use an address
// read from a table as a CPU pointer, offset or index. Byte ranges may not
// cross a page or the 49-bit limit, even if the next page is mapped.
fn offset(image: &Channel, dma: u64, va: u64, len: u64) -> Option<(u64, Access)> {
    let intra = va & (PAGE - 1);
    if len == 0 || len > PAGE - intra || va >= VA_END {
        return None;
    }
    let path = mmu::path(va)?;
    for (level, &idx) in path.iter().take(4).enumerate() {
        let raw = *image.get(level)?.get(idx)?;
        let next = dma.checked_add((level as u64 + 1) * PAGE)?;
        if mmu::decode_pde(u64::from_le(raw))? != (next, Sys) {
            return None;
        }
    }
    let raw = *image[4].get(path[4])?;
    let (pa, Sys, rights, false) = mmu::decode_pte(u64::from_le(raw))? else {
        return None;
    };
    let page = pa.checked_sub(dma)?;
    // The five table pages and the USERD page are never payload.
    if !(5 * PAGE..10 * PAGE).contains(&page) || rights == Access::Atomic {
        return None;
    }
    Some((page + intra, rights))
}

// channel_stage verifies every word, including the packet, guard pages and
// zero PUT. Separately walk its five GPU VAs to confirm the SYS byte offsets.
fn staged_offsets(image: &Channel, dma: u64) -> bool {
    const WINDOW: u64 = 0x80_4020_0000;
    (0..5).all(|n| {
        let start = WINDOW + (1 + 2 * n) * PAGE;
        let access = match n {
            2 | 4 => Access::ReadWrite,
            _ => Access::ReadOnly,
        };
        offset(image, dma, start, PAGE) == Some(((5 + n) * PAGE, access))
    })
}

fn geometry(cfg: &Config) -> Option<Report> {
    let [root, channel, mask, slot, device, epoch, owner, prepare] = *cfg;
    let channel_end = channel.checked_add(size_of::<Channel>() as u64)?;
    let root_end = root.checked_add(PAGE)?;
    if root == 0
        || channel == 0
        || !(root | channel).is_multiple_of(PAGE)
        || !(0xffff_ffff..1 << 47).contains(&mask)
        || mask & (mask + 1) != 0
        || root_end - 1 > mask
        || channel_end - 1 > mask
        || (root < channel_end && channel < root_end)
        || slot >= 32
        || !(1..=1 << 32).contains(&device)
        || epoch == 0
        || owner == 0
        || prepare > 1
    {
        return None;
    }
    Some([
        root,
        u64::from(ENTRIES),
        u64::from(FLAGS),
        0,
        VA_END,
        channel,
        mask,
        slot,
        device,
        epoch,
        owner,
        PAGE,
    ])
}

fn separate(spans: [(usize, usize); 4]) -> bool {
    for (i, &(base, len)) in spans.iter().enumerate() {
        let Some(end) = base.checked_add(len) else {
            return false;
        };
        if base == 0
            || !base.is_multiple_of(align_of::<u64>())
            || spans
                .iter()
                .take(i)
                .any(|&(p, size)| p < end && base < p + size)
        {
            return false;
        }
    }
    true
}

/// cfg = root IOVA, channel IOVA, mask, channel slot, packed BDF + 1,
/// device generation, owner, prepare. Mode 1 binds an already empty page.
/// Mode 0 checks the binding before SET and again after confirmed UNSET.
/// report = root IOVA, entries, flags, VA start, exclusive VA end, channel
/// IOVA, mask, slot, BDF + 1, generation, owner, root backing size in bytes.
///
/// # Safety
/// Caller supplies initialized, CPU-owned, disjoint, u64-aligned buffers
/// of 8, 11*512, 512 and 12 qwords respectively. Check DMA separation from
/// all other allocations and the physical device profile in the PCI owner.
/// The root is a dedicated coherent page. Serialize the lifecycle, use DMA
/// barriers, keep the same binding and never inspect a device-owned page.
/// Hold backing until revocation and drain or proven reset. This function
/// neither submits an RPC nor repairs any unexpected device writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_mmu_root(
    cfg: *const u64,
    channel: *mut u8,
    root: *const u64,
    report: *mut u64,
) -> i32 {
    if !separate([
        (cfg.addr(), size_of::<Config>()),
        (channel.addr(), size_of::<Channel>()),
        (root.addr(), size_of::<Table>()),
        (report.addr(), size_of::<Report>()),
    ]) {
        return INVALID;
    }
    // SAFETY: checked extents and caller's exclusive ownership.
    let cfg = unsafe { &*cfg.cast::<Config>() };
    let Some(binding) = geometry(cfg) else {
        return INVALID;
    };
    let out = unsafe { &mut *report.cast::<Report>() };
    if cfg[7] == 0 && out.iter().zip(&binding).any(|(a, b)| a != b) {
        return STALE;
    }
    // SAFETY: the CPU retains this private channel, including after UNSET.
    let rc = unsafe {
        channel_stage::gcl_channel_stage(
            channel,
            size_of::<Channel>(),
            cfg[1],
            cfg[2],
            cfg[3] as u32,
            0,
        )
    };
    if rc != 0 {
        return rc;
    }
    // SAFETY: the temporary staging borrow has ended.
    if !staged_offsets(unsafe { &*channel.cast::<Channel>() }, cfg[1]) {
        return BAD_IMAGE;
    }
    // Re-read all four PDEs AND all padding. Never follow or erase changes.
    for i in 0..PAGE as usize / 8 {
        // SAFETY: one aligned qword inside the caller-owned coherent page.
        if unsafe { root.add(i).read_volatile() } != 0 {
            return BAD_IMAGE;
        }
    }
    if cfg[7] == 1 {
        *out = binding;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use Access::{ReadOnly, ReadWrite};

    const DMA: u64 = 0x4321_0000_0000;
    const PD: u64 = (1 << 47) - PAGE;
    const MASK: u64 = (1 << 47) - 1;
    const WINDOW: u64 = 0x80_4020_0000;
    const CONFIG: Config = [PD, DMA, MASK, 31, 0x1234_0101, 2, 9, 1];

    struct Probe {
        cfg: Config,
        channel: Box<Channel>,
        root: Table,
        report: Report,
    }

    impl Probe {
        fn new() -> Self {
            let mut channel = Box::new([[0; 512]; 11]);
            assert_eq!(
                unsafe {
                    channel_stage::gcl_channel_stage(
                        channel.as_mut_ptr().cast(),
                        size_of::<Channel>(),
                        DMA,
                        MASK,
                        31,
                        1,
                    )
                },
                0
            );
            Self {
                cfg: CONFIG,
                channel,
                root: [0; 512],
                report: [0; 12],
            }
        }

        fn run(&mut self) -> i32 {
            unsafe {
                gcl_mmu_root(
                    self.cfg.as_ptr(),
                    self.channel.as_mut_ptr().cast(),
                    self.root.as_ptr(),
                    self.report.as_mut_ptr(),
                )
            }
        }

        fn reject(&mut self, rc: i32) {
            let saved = (self.root, self.report);
            assert_eq!(self.run(), rc);
            assert_eq!((self.root, self.report), saved);
        }
    }

    #[test]
    fn registration_uses_only_a_dedicated_empty_root_and_full_49_bit_geometry() {
        let mut p = Probe::new();
        let original = p.channel.clone();
        assert_ne!(original[0][0], 0);
        p.cfg[7] = 0;
        p.reject(STALE);
        p.cfg[7] = 1;
        assert_eq!(p.run(), 0);
        assert_eq!(
            p.report,
            [PD, 4, 1, 0, 1 << 49, DMA, MASK, 31, 0x1234_0101, 2, 9, 4096]
        );
        for i in 0..4 {
            let from = (i as u64) << 47;
            assert_eq!(mmu::path(from).unwrap()[0], i);
            assert_eq!(mmu::path(from + (1 << 47) - 1).unwrap()[0], i);
        }
        assert!(mmu::path(1 << 49).is_none());
        p.cfg[7] = 0;
        assert_eq!(p.run(), 0); // pre-SET
        assert_eq!(p.run(), 0); // post-UNSET
        assert_eq!(p.root, [0; 512]);
        assert_eq!(p.channel, original);
    }

    #[test]
    fn byte_offsets_guards_and_service_pages_are_separate_from_user_memory() {
        let mut p = Probe::new();
        for (i, rights) in [ReadOnly, ReadOnly, ReadWrite, ReadOnly, ReadWrite]
            .into_iter()
            .enumerate()
        {
            let va = WINDOW + (1 + 2 * i as u64) * PAGE;
            let at = (5 + i as u64) * PAGE;
            assert_eq!(offset(&p.channel, DMA, va, PAGE), Some((at, rights)));
            assert_eq!(
                offset(&p.channel, DMA, va + PAGE - 1, 1),
                Some((at + PAGE - 1, rights))
            );
            for (addr, len) in [
                (va - 1, 1),
                (va, 0),
                (va + PAGE, 1),
                (va + 1, PAGE),
                (va, u64::MAX),
            ] {
                assert!(offset(&p.channel, DMA, addr, len).is_none());
            }
        }
        for va in [
            0,
            1 << 32,
            (1 << 32) + (1 << 29) - 1,
            VA_END - 1,
            VA_END,
            u64::MAX,
        ] {
            assert!(offset(&p.channel, DMA, va, 1).is_none());
        }
        for page in [0, 1, 2, 3, 4, 10, 11] {
            p.channel[4][1] = mmu::pte(DMA + page * PAGE, Sys, ReadOnly, false)
                .unwrap()
                .to_le();
            assert!(offset(&p.channel, DMA, WINDOW + PAGE, 1).is_none());
            p.reject(BAD_IMAGE);
        }
    }

    #[test]
    fn any_directory_or_padding_change_is_rejected_without_repair() {
        let mut p = Probe::new();
        p.root[0] = p.channel[0][0];
        p.reject(BAD_IMAGE);
        p.root[0] = 0;
        assert_eq!(p.run(), 0);
        p.cfg[7] = 0;
        for i in 0..512 {
            p.root[i] = p.channel[0][0];
            p.reject(BAD_IMAGE);
            p.root[i] = 0;
        }
        for page in 0..11 {
            p.channel[page][0] ^= 1;
            p.reject(BAD_IMAGE);
            p.channel[page][0] ^= 1;
        }
        assert_eq!(p.run(), 0);
    }

    #[test]
    fn stale_slot_owner_domain_or_registration_cannot_be_reused() {
        let mut p = Probe::new();
        assert_eq!(p.run(), 0);
        p.cfg[7] = 0;
        for i in 0..12 {
            p.report[i] ^= 1;
            p.reject(STALE);
            p.report[i] ^= 1;
        }
        for (i, v) in [
            (0, PD - PAGE),
            (1, DMA - PAGE),
            (3, 0),
            (4, 0x101),
            (5, 3),
            (6, 10),
        ] {
            p.cfg[i] = v;
            p.reject(STALE);
            p.cfg[i] = CONFIG[i];
        }
        assert_eq!(p.run(), 0);
    }

    #[test]
    fn dma_aliases_misalignment_wrapping_and_mask_violations_fail_closed() {
        let mut p = Probe::new();
        for i in 0..11 {
            p.cfg[0] = DMA + i * PAGE;
            p.reject(INVALID);
        }
        for root in [DMA - PAGE, DMA + 11 * PAGE] {
            p.cfg[0] = root;
            assert!(geometry(&p.cfg).is_some());
        }
        p.cfg = CONFIG;
        for (i, v) in [
            (0, 0),
            (0, PD + 1),
            (0, PD + PAGE),
            (0, u64::MAX - PAGE + 1),
            (1, 0),
            (1, DMA + 1),
            (1, PD),
            (1, u64::MAX - PAGE + 1),
            (2, MASK - 1),
            (2, MASK >> 1),
            (2, u64::MAX),
            (3, 32),
            (4, 0),
            (4, (1 << 32) + 1),
            (5, 0),
            (6, 0),
            (7, 2),
        ] {
            p.cfg[i] = v;
            p.reject(INVALID);
            p.cfg[i] = CONFIG[i];
        }
        assert!(geometry(&[0x1000, 0x2000, 0xffff_ffff, 0, 1 << 32, 1, 1, 1]).is_some());
        assert!(geometry(&[0x1000, 0x2000, 0x7fff_ffff, 0, 1, 1, 1, 1]).is_none());
    }

    #[test]
    fn overlapping_or_unaligned_host_extents_are_rejected_before_borrow() {
        let mut p = Probe::new();
        let channel = p.channel.as_mut_ptr().cast::<u8>();
        for root in [
            core::ptr::null(),
            core::ptr::without_provenance(usize::MAX - 7),
            channel.wrapping_add(size_of::<Channel>() - 8).cast(),
            p.cfg.as_ptr(),
            p.report.as_ptr(),
            p.root.as_ptr().cast::<u8>().wrapping_add(1).cast(),
        ] {
            assert_eq!(
                unsafe { gcl_mmu_root(p.cfg.as_ptr(), channel, root, p.report.as_mut_ptr()) },
                INVALID
            );
        }
    }
}
