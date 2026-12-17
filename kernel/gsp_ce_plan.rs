// SPDX-License-Identifier: GPL-2.0-only
//! CPU-only R535.113.01 GA102 draft. No RM transport, device access or publication.
//! Stopped allocation uses a separate empty SYS root. Only the data model
//! has a mapped ring, BIND, SCHEDULE, copy object and doorbell token.
//! See docs/gsp-ce.md for the prerequisites that these bytes cannot establish.
use crate::{
    ce_context, channel_stage, mmu_root,
    nv_mmu::{Aperture, PAGE},
};

const FIFO_INFO: u32 = 0x2080_1112;
const METHOD_SIZE: u32 = 0x2080_2a08;
const TABLE_BYTES: usize = 12 + 32 * 100;
const COPY0: u32 = 9;
const SW: u32 = 0x2c;
const CHANNEL: u32 = 0xc56f;
const COPY: u32 = 0xc7b5;
const RING_VA: u64 = 0x80_4020_1000;
const DEVICE: u32 = 0xde1d_0000;
const VASPACE: u32 = 0x90f1_0000;
// NVIDIA 535.113.01 alloc/alloc_channel.h:146-156, NVOS04_FLAGS.
const DELAY_CHANNEL_SCHEDULING: u32 = 1 << 6;
type Image = [[u64; 512]; channel_stage::PAGES];
const _: () = assert!(size_of::<Image>() == 11 * 4096);

#[derive(Debug, PartialEq, Eq)]
enum Error {
    Reply,
    Route,
    Channel,
    Image,
    Memory,
    StaleBinding,
}

#[derive(Clone, Copy)]
struct Page {
    aperture: Aperture,
    address: u64,
}

#[derive(Clone, Copy)]
struct Request {
    client: u32,
    chid: u32,
    copy_index: u32, // expected result of GCL_CE_INFO, never an override
    slot: u32,
    stage_dma: u64,
    mask: u64,
    // Must match the selected directory model and RAMIN PDB.
    root: Page,
    instance: Page,
    userd: Page,
    method_dma: u64,
    method_bytes: u64,
    vram_end: u64,
}

#[derive(Debug, PartialEq, Eq)]
struct Alloc<const N: usize> {
    parent: u32,
    handle: u32,
    class: u32,
    params: [u8; N],
}

#[derive(Debug, PartialEq, Eq)]
struct Control<const N: usize> {
    object: u32,
    command: u32,
    params: [u8; N],
}

// A CPU-owned snapshot. The binding is the output of gcl_mmu_root(prepare=1).
// Its device, epoch and owner must still match the active snapshot.
struct EmptyRoot {
    words: [u64; 512],
    binding: [u64; 12],
    device: u64,
    epoch: u64,
    owner: u64,
}

enum Directory<'a> {
    Empty(&'a EmptyRoot),
    Staged,
}

// Complete output of the stopped path. It cannot carry a schedule command.
#[derive(Debug, PartialEq, Eq)]
struct ChannelDraft {
    client: u32,
    channel: Alloc<360>,
    root_dma: u64,
}

#[derive(Debug, PartialEq, Eq)]
struct DataPlan {
    setup: ChannelDraft,
    bind: Control<4>,
    schedule: Control<2>,
    copy: Alloc<8>,
    token: u32,
}

impl ChannelDraft {
    fn instance_image(&self, out: &mut [u8; 4096]) -> Result<(), i32> {
        ce_context::instance(self.root_dma, out)?;
        ce_context::verify(self.root_dma, out)
    }
}

// Only the parameter sections of two successful, correlated internal
// subdevice controls. RPC status, sequence and provenance are transport checks.
#[derive(Clone, Copy)]
struct Reply<'a> {
    command: u32,
    params: &'a [u8],
}

fn word(s: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([s[i], s[i + 1], s[i + 2], s[i + 3]])
}

// Independent CPU oracle for gsp_ce_info::select, scanning COPY0..9
// instead of firmware order. Return [eligible count, COPY index, runlist].
// PRI_BASE is an identity check only. Never use it as an MMIO pointer.
fn route(table: &[u8]) -> Result<[u32; 3], Error> {
    if table.len() != TABLE_BYTES || word(table, 0) != 0 || table[8] != 0 {
        return Err(Error::Reply);
    }
    let count = word(table, 4) as usize;
    if !(1..=32).contains(&count) {
        return Err(Error::Route);
    }
    let entries = table[12..12 + 100 * count].chunks_exact(100);
    let mut selected = [0, 0, u32::MAX];
    for index in 0..10 {
        let mut found = entries.clone().filter(|e| word(e, 8) == COPY0 + index);
        let Some(e) = found.next() else { continue };
        let id = word(e, 12);
        let pri = word(e, 44);
        if found.next().is_some()
            || id > 255
            || matches!(pri, 0 | u32::MAX)
            || !(1..=2).contains(&word(e, 80))
        {
            return Err(Error::Route);
        }
        // The CE itself must be the only non-SW row with this id or base.
        // NVKM ignores SW, and GCL requires a dedicated runlist even if
        // NVIF could fall back to a shared graphics/copy engine.
        if entries
            .clone()
            .filter(|s| word(s, 8) != SW && (word(s, 12) == id || word(s, 44) == pri))
            .count()
            == 1
        {
            selected[0] += 1;
            if id < selected[2] {
                selected[1] = index;
                selected[2] = id;
            }
        }
    }
    (selected[0] > 0).then_some(selected).ok_or(Error::Route)
}

// R535 uses separate VIDMEM allocations for the instance and USERD.
// RAMFC is the first 512 bytes of the instance, not a third allocation.
fn validate(r: &Request, size: u32) -> Result<(), Error> {
    if r.client != 0xc1d0_0001 || r.chid >= 2048 {
        return Err(Error::Channel);
    }
    let vid = |p: Page| {
        p.aperture == Aperture::Vram
            && p.address >= 1 << 20
            && p.address.is_multiple_of(PAGE)
            && p.address
                .checked_add(PAGE)
                .is_some_and(|end| end <= r.vram_end)
    };
    if r.vram_end > 1 << 37
        || !r.vram_end.is_multiple_of(PAGE)
        || !vid(r.instance)
        || !vid(r.userd)
        || r.instance.address == r.userd.address
        || r.root.aperture != Aperture::Sys
        || r.method_dma == 0
        || !r.method_dma.is_multiple_of(PAGE)
        || !(1..=65536).contains(&size)
        || r.method_bytes < u64::from(size)
    {
        return Err(Error::Memory);
    }
    // The image checker already bounded stage_dma and the mask. Validate
    // the whole supplied method allocation, not just its advertised prefix.
    let end = r
        .method_dma
        .checked_add(r.method_bytes)
        .ok_or(Error::Memory)?;
    let stage_end = r
        .stage_dma
        .checked_add(size_of::<Image>() as u64)
        .ok_or(Error::Memory)?;
    let root_end = r.root.address.checked_add(PAGE).ok_or(Error::Memory)?;
    if end - 1 > r.mask
        || (r.method_dma < stage_end && r.stage_dma < end)
        || (r.method_dma < root_end && r.root.address < end)
    {
        return Err(Error::Memory);
    }
    Ok(())
}

fn descriptor(out: &mut [u8], base: u64, size: u64, space: u32, cache: u32) {
    out[..8].copy_from_slice(&base.to_le_bytes());
    out[8..16].copy_from_slice(&size.to_le_bytes());
    out[16..20].copy_from_slice(&space.to_le_bytes());
    out[20..24].copy_from_slice(&cache.to_le_bytes());
}

fn directory_flags(r: &Request, image: &mut Image, directory: Directory<'_>) -> Result<u32, Error> {
    match directory {
        Directory::Empty(root) => {
            let cfg = [
                r.root.address,
                r.stage_dma,
                r.mask,
                u64::from(r.slot),
                root.device,
                root.epoch,
                root.owner,
                0,
            ];
            let mut binding = root.binding;
            // SAFETY: disjoint, aligned, initialized CPU arrays, no device ownership.
            // Mode 0 checks the full binding, the unpublished channel as a
            // negative control, all four empty PDEs and every padding word.
            let rc = unsafe {
                mmu_root::gcl_mmu_root(
                    cfg.as_ptr(),
                    image.as_mut_ptr().cast(),
                    root.words.as_ptr(),
                    binding.as_mut_ptr(),
                )
            };
            match rc {
                0 => Ok(DELAY_CHANNEL_SCHEDULING),
                -116 => Err(Error::StaleBinding),
                -84 => Err(Error::Image),
                _ => Err(Error::Memory),
            }
        }
        Directory::Staged => {
            if r.root.address != r.stage_dma {
                return Err(Error::Memory);
            }
            // SAFETY: private initialized aligned image, no aliases or device access.
            // prepare=0 verifies the entire draft, including USERD=0 and the C7B5 packet.
            let rc = unsafe {
                channel_stage::gcl_channel_stage(
                    image.as_mut_ptr().cast(),
                    size_of::<Image>(),
                    r.stage_dma,
                    r.mask,
                    r.slot,
                    0,
                )
            };
            if rc != 0 {
                return Err(Error::Image);
            }
            Ok(0)
        }
    }
}

fn channel(
    r: &Request,
    image: &mut Image,
    directory: Directory<'_>,
    table: Reply<'_>,
    method: Reply<'_>,
) -> Result<(ChannelDraft, u32, u32), Error> {
    if table.command != FIFO_INFO || method.command != METHOD_SIZE {
        return Err(Error::Reply);
    }
    let [_, index, runlist] = route(table.params)?;
    if r.copy_index != index {
        return Err(Error::Route);
    }
    let engine = COPY0 + index;
    let size = u32::from_le_bytes(method.params.try_into().map_err(|_| Error::Reply)?);
    let mode_flags = directory_flags(r, image, directory)?;
    validate(r, size)?;
    let handle = 0xf1f0_0000 | r.chid;
    let mut params = [0u8; 360];
    // NV_CHANNEL_ALLOC_PARAMS, physical channel, nonprivileged, runqueue 0.
    // Fix the page only. Leave cid zero as in r535_chan_alloc().
    let flags = (r.chid % 8) << 8 | (r.chid / 8) << 12 | 1 << 21 | mode_flags;
    // In the stopped model this is deliberately unmapped. Preserve the
    // same ring geometry without giving the empty directory access to it.
    params[8..16].copy_from_slice(&RING_VA.to_le_bytes());
    params[16..20].copy_from_slice(&512u32.to_le_bytes());
    params[20..24].copy_from_slice(&flags.to_le_bytes());
    params[28..32].copy_from_slice(&VASPACE.to_le_bytes());
    params[128..132].copy_from_slice(&engine.to_le_bytes());
    descriptor(&mut params[144..168], r.instance.address, PAGE, 2, 1);
    descriptor(&mut params[168..192], r.userd.address, 512, 2, 1);
    descriptor(&mut params[192..216], r.instance.address, 512, 2, 1);
    descriptor(&mut params[216..240], r.method_dma, u64::from(size), 1, 0);
    params[244] = (1 << 2) | (1 << 4); // USER, notifier NONE, ECC notifier NONE
    let setup = ChannelDraft {
        client: r.client,
        channel: Alloc {
            parent: DEVICE,
            handle,
            class: CHANNEL,
            params,
        },
        root_dma: r.root.address,
    };
    Ok((setup, engine, runlist))
}

fn stopped_plan(
    r: &Request,
    image: &mut Image,
    root: &EmptyRoot,
    table: Reply<'_>,
    method: Reply<'_>,
) -> Result<ChannelDraft, Error> {
    let (setup, _, _) = channel(r, image, Directory::Empty(root), table, method)?;
    Ok(setup)
}

fn data_plan(
    r: &Request,
    image: &mut Image,
    table: Reply<'_>,
    method: Reply<'_>,
) -> Result<DataPlan, Error> {
    let (setup, engine, runlist) = channel(r, image, Directory::Staged, table, method)?;
    let handle = setup.channel.handle;
    let mut ce = [0; 8];
    ce[..4].copy_from_slice(&1u32.to_le_bytes());
    ce[4..].copy_from_slice(&engine.to_le_bytes());
    Ok(DataPlan {
        setup,
        bind: Control {
            object: handle,
            command: 0xa06f_0104,
            params: engine.to_le_bytes(),
        },
        schedule: Control {
            object: handle,
            command: 0xa06f_0103,
            params: [1, 0],
        },
        copy: Alloc {
            parent: handle,
            handle: (4 << 16) | COPY,
            class: COPY,
            params: ce,
        },
        token: (runlist << 16) | r.chid,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use Aperture::{Sys, Vram};

    fn fixture() -> (Request, Box<Image>, [u8; 3212]) {
        let r = Request {
            client: 0xc1d0_0001,
            chid: 43,
            copy_index: 3,
            slot: 7,
            stage_dma: 0x3456_7800_0000,
            mask: (1 << 47) - 1,
            root: Page {
                aperture: Sys,
                address: 0x3456_7800_0000,
            },
            instance: Page {
                aperture: Vram,
                address: 0x3_0000_1000,
            },
            userd: Page {
                aperture: Vram,
                address: 0x3_0000_2000,
            },
            method_dma: 0x7fff_ffff_e000,
            method_bytes: 8192,
            vram_end: 0x3_0000_3000,
        };
        let mut im = Box::new([[0; 512]; 11]);
        // SAFETY: fresh private host buffer of exactly eleven pages.
        let rc = unsafe {
            channel_stage::gcl_channel_stage(
                im.as_mut_ptr().cast(),
                11 * 4096,
                r.stage_dma,
                r.mask,
                r.slot,
                1,
            )
        };
        assert_eq!(rc, 0);
        let mut t = [0; 3212];
        t[4] = 2;
        // GR0, then COPY3 on a different runlist. Outside the table, leave
        // unrelated fields zero. No pointers to either synthetic register base.
        t[20] = 1;
        t[24] = 4;
        t[58] = 0x80;
        t[120] = 12;
        t[124] = 9;
        t[158] = 0x81;
        t[192] = 1;
        (r, im, t)
    }

    fn draft(r: &Request, im: &mut Image, t: &[u8]) -> Result<DataPlan, Error> {
        data_plan(
            r,
            im,
            Reply {
                command: 0x2080_1112,
                params: t,
            },
            Reply {
                command: 0x2080_2a08,
                params: &[0, 0x18, 0, 0],
            },
        )
    }

    fn empty_fixture() -> (Request, Box<Image>, [u8; 3212], EmptyRoot) {
        let (mut r, mut im, t) = fixture();
        r.root.address = 0x4567_0000_0000;
        let mut root = EmptyRoot {
            words: [0; 512],
            binding: [0; 12],
            device: 0x1201,
            epoch: 5,
            owner: 9,
        };
        let cfg = [
            r.root.address,
            r.stage_dma,
            r.mask,
            r.slot.into(),
            root.device,
            root.epoch,
            root.owner,
            1,
        ];
        // SAFETY: fresh CPU buffers, disjoint, aligned and exclusively owned.
        let rc = unsafe {
            mmu_root::gcl_mmu_root(
                cfg.as_ptr(),
                im.as_mut_ptr().cast(),
                root.words.as_ptr(),
                root.binding.as_mut_ptr(),
            )
        };
        assert_eq!(rc, 0);
        (r, im, t, root)
    }

    fn stopped(
        r: &Request,
        im: &mut Image,
        t: &[u8],
        root: &EmptyRoot,
    ) -> Result<ChannelDraft, Error> {
        stopped_plan(
            r,
            im,
            root,
            Reply {
                command: FIFO_INFO,
                params: t,
            },
            Reply {
                command: METHOD_SIZE,
                params: &6144u32.to_le_bytes(),
            },
        )
    }

    #[test]
    fn stopped_channel_has_only_delayed_allocation_and_empty_sys_pdb() {
        let (r, mut im, t, root) = empty_fixture();
        let before = im.clone();
        let binding = root.binding;
        let p = stopped(&r, &mut im, &t, &root).unwrap();
        let mut ramin = [0xff; 4096];
        p.instance_image(&mut ramin).unwrap();
        // Exhaustive destructuring: adding any control, child or token to
        // the stopped result must also change this test.
        let ChannelDraft {
            client,
            channel,
            root_dma,
        } = p;
        assert_eq!(client, 0xc1d0_0001);
        assert_eq!(root_dma, 0x4567_0000_0000);
        let pdb = 0x4567_0000_0c06u64;
        assert_eq!(&ramin[0x200..0x208], &pdb.to_le_bytes());
        assert_eq!(&ramin[0x2a0..0x2a8], &pdb.to_le_bytes());
        assert!(ramin[..0x200].iter().all(|&b| b == 0));
        assert_eq!(word(&channel.params, 20), 0x0020_5340);
        assert_eq!(word(&channel.params, 244), 0x14);
        let mut data = r;
        data.root.address = data.stage_dma;
        let mut expected = draft(&data, &mut im, &t).unwrap().setup.channel;
        // The entire C56F allocation differs by exactly bit 6 of flags.
        expected.params[20] |= 0x40;
        assert_eq!(channel, expected);
        assert_eq!(im, before);
        assert_eq!(root.words, [0; 512]);
        assert_eq!(root.binding, binding);
    }

    #[test]
    fn stopped_and_mapped_directories_are_not_interchangeable() {
        let (r, mut im, t, root) = empty_fixture();
        assert_eq!(draft(&r, &mut im, &t), Err(Error::Memory));
        for pa in [
            0,
            r.stage_dma,
            r.stage_dma + 10 * PAGE,
            r.mask + 1,
            r.root.address + 8,
        ] {
            let mut other = r;
            other.root.address = pa;
            assert_eq!(stopped(&other, &mut im, &t, &root), Err(Error::Memory));
        }
        let mut vid = r;
        vid.root.aperture = Vram;
        assert_eq!(stopped(&vid, &mut im, &t, &root), Err(Error::Memory));
        for dma in [r.root.address - PAGE, r.root.address] {
            let other = Request {
                method_dma: dma,
                ..r
            };
            assert_eq!(stopped(&other, &mut im, &t, &root), Err(Error::Memory));
        }
        let adjacent = Request {
            method_dma: r.root.address + PAGE,
            ..r
        };
        assert!(stopped(&adjacent, &mut im, &t, &root).is_ok());
    }

    #[test]
    fn stopped_root_rejects_all_modified_words_and_stale_bindings_without_repair() {
        let (r, mut im, t, mut root) = empty_fixture();
        for i in 0..root.words.len() {
            root.words[i] = 1;
            assert_eq!(stopped(&r, &mut im, &t, &root), Err(Error::Image));
            assert_eq!(root.words[i], 1);
            root.words[i] = 0;
        }
        for i in 0..root.binding.len() {
            root.binding[i] ^= 1;
            assert_eq!(stopped(&r, &mut im, &t, &root), Err(Error::StaleBinding));
            root.binding[i] ^= 1;
        }
        root.epoch += 1;
        assert_eq!(stopped(&r, &mut im, &t, &root), Err(Error::StaleBinding));
        root.epoch -= 1;
        im[10][0x88 / 8] = 1 << 32;
        assert_eq!(stopped(&r, &mut im, &t, &root), Err(Error::Image));
        assert_eq!(im[10][0x88 / 8], 1 << 32);
    }

    #[test]
    fn stopped_plan_uses_both_pinned_pages_and_no_schedule_for_all_chid_boundaries() {
        let (mut r, mut im, t, root) = empty_fixture();
        let ranges = [crate::vram::Range {
            start: 0x300000,
            end: 0x302000,
        }];
        let report = crate::ce_vram::with_pinned(
            root.device,
            root.epoch,
            root.owner,
            r.vram_end,
            &ranges,
            |ramin, userd| {
                r.instance.address = ramin;
                r.userd.address = userd;
                for (chid, flags) in [
                    (0, 0x200040),
                    (7, 0x200740),
                    (8, 0x201040),
                    (2047, 0x2ff740),
                ] {
                    r.chid = chid;
                    let c = stopped(&r, &mut im, &t, &root).unwrap().channel;
                    assert_eq!(word(&c.params, 20), flags);
                    assert_eq!(word(&c.params, 144), 0x300000);
                    assert_eq!(word(&c.params, 168), 0x301000);
                    assert_eq!(word(&c.params, 192), 0x300000);
                }
                Ok(())
            },
        );
        assert_eq!(report, Ok([2, 0, 2, 2]));
    }

    #[test]
    fn allocation_matches_r535_offsets_and_unpublished_sys_stage() {
        let (r, mut im, t) = fixture();
        let before = im.clone();
        let p = draft(&r, &mut im, &t).unwrap();
        assert_eq!(im, before);
        assert_eq!(
            (
                p.setup.client,
                p.setup.channel.parent,
                p.setup.channel.handle,
                p.setup.channel.class
            ),
            (0xc1d0_0001, 0xde1d_0000, 0xf1f0_002b, 0xc56f)
        );
        // Independent expected dwords, including zero padding, notifier and CC fields.
        let mut d = [0u32; 90];
        d[2..6].copy_from_slice(&[0x4020_1000, 0x80, 512, 0x0020_5300]);
        d[7] = 0x90f1_0000;
        d[32] = 12;
        d[36..42].copy_from_slice(&[0x1000, 3, 4096, 0, 2, 1]);
        d[42..48].copy_from_slice(&[0x2000, 3, 512, 0, 2, 1]);
        d[48..54].copy_from_slice(&[0x1000, 3, 512, 0, 2, 1]);
        d[54..60].copy_from_slice(&[0xffff_e000, 0x7fff, 6144, 0, 1, 0]);
        d[61] = 0x14;
        assert_eq!(
            p.setup.channel.params.as_chunks::<4>().0,
            d.map(u32::to_le_bytes)
        );
        assert_eq!(
            p.bind,
            Control {
                object: 0xf1f0_002b,
                command: 0xa06f_0104,
                params: [12, 0, 0, 0]
            }
        );
        assert_eq!(
            p.schedule,
            Control {
                object: 0xf1f0_002b,
                command: 0xa06f_0103,
                params: [1, 0]
            }
        );
        assert_eq!(
            p.copy,
            Alloc {
                parent: 0xf1f0_002b,
                handle: 0x4_c7b5,
                class: 0xc7b5,
                params: [1, 0, 0, 0, 12, 0, 0, 0]
            }
        );
        assert_eq!(p.token, 0x0009_002b);
        // Ring VA, its DMA backing and the first push VA occupy three domains.
        let path = crate::nv_mmu::path(RING_VA).unwrap();
        assert_eq!(path, [0, 2, 2, 3, 1]);
        assert_eq!(
            crate::nv_mmu::decode_pte(u64::from_le(im[4][path[4]]))
                .unwrap()
                .0,
            r.stage_dma + 5 * PAGE
        );
        assert_eq!(u64::from_le(im[5][0]), 0x4480_4020_3000);
        assert_eq!(u64::from_le(im[6][0]), 0xc7b5_2001_8000);
    }

    #[test]
    fn instance_reconstructs_one_subcontext_without_touching_ramfc() {
        let (r, mut im, t) = fixture();
        let mut out = [0xff; 4096];
        draft(&r, &mut im, &t)
            .unwrap()
            .setup
            .instance_image(&mut out)
            .unwrap();
        for (i, q) in out.as_chunks::<8>().0.iter().enumerate() {
            let expected = match i * 8 {
                0x200 | 0x2a0 => 0x3456_7800_0c06,
                0x208 => 0x1_ffff_ffff_ffff,
                0x298 => 1,
                off @ 0x2b0..=0x690 if off % 16 == 0 => 0x1_0000_0001,
                _ => 0,
            };
            assert_eq!(u64::from_le_bytes(*q), expected);
        }
    }

    #[test]
    fn chid_flags_token_and_engine_are_independent_of_stage_slot() {
        let (mut r, mut im, mut t) = fixture();
        r.copy_index = 9;
        t[120] = 18;
        t[124] = 63;
        for (id, flags) in [
            (0, 0x200000),
            (7, 0x200700),
            (8, 0x201000),
            (2047, 0x2ff700),
        ] {
            r.chid = id;
            let p = draft(&r, &mut im, &t).unwrap();
            assert_eq!(word(&p.setup.channel.params, 20), flags);
            assert_eq!(p.token, (63 << 16) | id);
            assert_eq!(p.bind.params, [18, 0, 0, 0]);
            assert_eq!(word(&p.copy.params, 4), 18);
        }
        r.chid = 2048;
        assert_eq!(draft(&r, &mut im, &t), Err(Error::Channel));
        r.chid = 0;
        r.client ^= 1;
        assert_eq!(draft(&r, &mut im, &t), Err(Error::Channel));
    }

    #[test]
    fn ga102_discovery_summary_selects_copy2_even_with_sw_and_gr() {
        let (mut r, mut im, mut t) = fixture();
        // Synthetic topology matching the scalar GCL_CE_INFO result.
        // GR0 shares COPY0. SW is not a hardware engine. Of three dedicated
        // runlists, COPY2 has the lowest id irrespective of table order.
        let mut rows = [(1, 0), (9, 0), (13, 3), (12, 2), (11, 1), (0x2c, 1)];
        r.copy_index = 2;
        r.method_dma = 0x7fff_fffe_0000;
        r.method_bytes = 20480;
        for _ in 0..rows.len() {
            t.fill(0);
            t[4] = rows.len() as u8;
            for (row, &(kind, id)) in t[12..].chunks_exact_mut(100).zip(&rows) {
                row[8] = kind;
                row[12] = id;
                row[46] = 0x80 + id;
                row[80] = 1;
            }
            assert_eq!(route(&t), Ok([3, 2, 1]));
            let p = data_plan(
                &r,
                &mut im,
                Reply {
                    command: FIFO_INFO,
                    params: &t,
                },
                Reply {
                    command: METHOD_SIZE,
                    params: &20480u32.to_le_bytes(),
                },
            )
            .unwrap();
            assert_eq!(word(&p.setup.channel.params, 224), 20480);
            assert_eq!(p.token, (1 << 16) | r.chid);
            assert_eq!(p.bind.params, 11u32.to_le_bytes());
            assert_eq!(word(&p.copy.params, 4), 11);
            // COPY3 is available, but disagrees with the selected engine.
            let stale = Request { copy_index: 3, ..r };
            assert_eq!(draft(&stale, &mut im, &t), Err(Error::Route));
            rows.rotate_left(1);
        }
    }

    #[test]
    fn runlist_uses_all_eight_bits_and_never_truncates() {
        let (r, mut im, mut t) = fixture();
        t[20] = 0x2c;
        t[58] = 0x81;
        for id in [0u32, 63, 64, 255, 256, u32::MAX] {
            t[124..128].copy_from_slice(&id.to_le_bytes());
            let result = draft(&r, &mut im, &t);
            if id <= 255 {
                assert_eq!(result.unwrap().token, (id << 16) | r.chid);
            } else {
                assert_eq!(result, Err(Error::Route));
            }
        }
    }

    #[test]
    fn invalid_unselected_ce_or_oversized_method_invalidates_discovery() {
        let (mut r, mut im, mut t) = fixture();
        t[20] = 18;
        t[24] = 10;
        t[92] = 2;
        assert_eq!(route(&t), Ok([2, 3, 9]));
        t[92] = 0;
        assert_eq!(route(&t), Err(Error::Route));
        t[92] = 2;
        t[4] = 3;
        t.copy_within(12..112, 212);
        assert_eq!(route(&t), Err(Error::Route));
        t[4] = 2;
        r.method_dma = 0x7fff_fffe_0000;
        r.method_bytes = 131072;
        for size in [1u32, 65536, 65537] {
            let result = data_plan(
                &r,
                &mut im,
                Reply {
                    command: FIFO_INFO,
                    params: &t,
                },
                Reply {
                    command: METHOD_SIZE,
                    params: &size.to_le_bytes(),
                },
            );
            if size > 65536 {
                assert_eq!(result, Err(Error::Memory));
            } else {
                assert_eq!(word(&result.unwrap().setup.channel.params, 224), size);
            }
        }
    }

    #[test]
    fn rejects_partial_mixed_ambiguous_and_unknown_fifo_replies() {
        let (r, mut im, t) = fixture();
        for (off, value) in [
            (0, 1),
            (4, 33),
            (4, 0),
            (8, 1),
            (20, 12),
            (24, 9),
            (58, 0x81),
            (120, 19),
            (125, 1),
            (158, 0),
            (192, 0),
            (192, 3),
        ] {
            let mut bad = t;
            bad[off] = value;
            assert!(draft(&r, &mut im, &bad).is_err(), "offset {off}");
        }
        assert_eq!(draft(&r, &mut im, &t[..3211]), Err(Error::Reply));
        let table = Reply {
            command: FIFO_INFO,
            params: &t,
        };
        for (command, params) in [(FIFO_INFO, &[0, 1, 0, 0][..]), (METHOD_SIZE, &[1, 2][..])] {
            assert_eq!(
                data_plan(&r, &mut im, table, Reply { command, params }),
                Err(Error::Reply)
            );
        }
        for size in [0u32, 8193, u32::MAX] {
            let method = Reply {
                command: METHOD_SIZE,
                params: &size.to_le_bytes(),
            };
            assert_eq!(data_plan(&r, &mut im, table, method), Err(Error::Memory));
        }
    }

    #[test]
    fn rejects_sys_userd_nonmatching_pd_and_overlapping_method_storage() {
        let (r, mut im, t) = fixture();
        let mut bad = [r; 12];
        bad[0].instance.aperture = Sys;
        bad[1].userd = Page {
            aperture: Sys,
            address: r.stage_dma + 10 * PAGE,
        };
        bad[2].userd = r.instance;
        bad[3].root.address += PAGE;
        bad[4].root.aperture = Vram;
        bad[5].method_dma += PAGE;
        bad[6].method_dma = r.stage_dma + 10 * PAGE;
        bad[7].method_dma = r.stage_dma - PAGE;
        bad[8].method_bytes = u64::MAX;
        bad[9].instance.address += 1;
        bad[10].vram_end -= PAGE;
        bad[11].userd.address = u64::MAX - PAGE + 1;
        for q in &bad {
            assert_eq!(draft(q, &mut im, &t), Err(Error::Memory));
        }
        let adjacent = Request {
            method_dma: r.stage_dma - 2 * PAGE,
            ..r
        };
        assert!(draft(&adjacent, &mut im, &t).is_ok());
    }

    #[test]
    fn rejects_each_changed_stage_page_without_repair() {
        let (r, mut im, t) = fixture();
        for page in 0..11 {
            im[page][0] ^= 1;
            let corrupted = im[page][0];
            assert_eq!(draft(&r, &mut im, &t), Err(Error::Image));
            assert_eq!(im[page][0], corrupted);
            im[page][0] ^= 1;
        }
    }
}
