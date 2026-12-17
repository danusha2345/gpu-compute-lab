// SPDX-License-Identifier: GPL-2.0-only
//! GA102 R535.113.01, one delayed C56F allocation under a private device.
//! Only RM payloads, with no MQ/VRPC header, BIND, SCHEDULE or submission.
//! Linux v7.3 nvkm/subdev/gsp/rm/{handles.h,r535/{alloc,fifo}.c,
//! r535/nvrm/{alloc,fifo}.h}. NVIDIA alloc/alloc_channel.h defines bit 6.

pub(crate) const CLIENT: u32 = 0xc1d0_0001;
pub(crate) const DEVICE: u32 = 0xde1d_0000;
pub(crate) const HANDLE: u32 = 0xf1f0_0000; // NVKM_RM_CHAN(0)
pub(crate) const CLASS: u32 = 0xc56f;
pub(crate) const RING_VA: u64 = 0x80_4020_1000;
const VA: u32 = 0x90f1_0000;
const COPY0: u32 = 9;
const PAGE: u64 = 4096;
const DELAY: u32 = 1 << 6;
const PAGE_FIXED: u32 = 1 << 21;
const PARAMS: usize = 360;
const ALLOC: [u32; 8] = [CLIENT, DEVICE, HANDLE, CLASS, 0, PARAMS as u32, 0, 0];
const FREE: [u32; 4] = [CLIENT, 0, HANDLE, 0];
const HEAD: usize = size_of_val(&ALLOC);
const _: () = assert!(HEAD == 32 && HEAD + PARAMS == 392 && size_of_val(&FREE) == 16);

struct Args {
    pages: [u64; 2], // local RAMIN and USERD physical offsets, in this order
    method_dma: u64,
    methods: u32,
    engine_index: u32,
    chid: u32,
    delay: bool,
}

impl Args {
    fn valid(&self) -> bool {
        self.chid < 2048
            && self.engine_index < 10
            && self.pages[0] != self.pages[1]
            && self
                .pages
                .iter()
                .all(|&p| (1 << 20..1 << 37).contains(&p) && p.is_multiple_of(PAGE))
            && (1..=65536).contains(&self.methods)
            && self.method_dma != 0
            && self.method_dma.is_multiple_of(PAGE)
            && self
                .method_dma
                .checked_add(u64::from(self.methods))
                .is_some_and(|end| end <= 1 << 47)
    }

    // NV_CHANNEL_ALLOC_PARAMS, byte offsets. Called only after valid().
    // Keep padding, reserved fields, privilege and runqueue zero. The
    // empty SYS root is already registered and has no mapping for RING_VA.
    fn word(&self, offset: usize) -> u32 {
        let [ramin, userd] = self.pages;
        match offset {
            8 => RING_VA as u32,
            12 => (RING_VA >> 32) as u32,
            16 => 512,
            20 => {
                PAGE_FIXED
                    | ((self.chid / 8) << 12)
                    | ((self.chid % 8) << 8)
                    | if self.delay { DELAY } else { 0 }
            }
            28 => VA,
            128 => COPY0 + self.engine_index,
            // NV_MEMORY_DESC_PARAMS { u64 base, size; u32 addressSpace, cacheAttrib; }
            144 | 192 => ramin as u32,
            148 | 196 => (ramin >> 32) as u32,
            152 => 4096,
            168 => userd as u32,
            172 => (userd >> 32) as u32,
            176 | 200 => 512,
            160 | 184 | 208 => 2, // VIDMEM
            164 | 188 | 212 => 1,
            216 => self.method_dma as u32,
            220 => (self.method_dma >> 32) as u32,
            224 => self.methods,
            232 => 1,                   // coherent SYS, cacheAttrib zero
            244 => (1 << 2) | (1 << 4), // USER, notifier NONE, ECC notifier NONE
            _ => 0,
        }
    }

    fn write(&self, out: &mut [u8; PARAMS]) -> Option<()> {
        if !self.valid() {
            return None;
        }
        for (i, dst) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *dst = self.word(i * 4).to_le_bytes();
        }
        Some(())
    }
}

// CPU models exercise all eligible CHIDs and both scheduling policies.
// The hardware encoder below exposes no such choice.
#[cfg(test)]
pub(crate) fn draft(
    chid: u32,
    delay: bool,
    pages: [u64; 2],
    method_dma: u64,
    methods: u32,
    engine_index: u32,
) -> Option<[u8; PARAMS]> {
    let mut out = [0; PARAMS];
    Args {
        pages,
        method_dma,
        methods,
        engine_index,
        chid,
        delay,
    }
    .write(&mut out)?;
    Some(out)
}

fn header(dst: &mut [u8], words: &[u32]) {
    for (out, v) in dst.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        *out = v.to_le_bytes();
    }
}

/// Caller holds both VRAM pages and the entire method allocation. Confirm
/// their ownership, cutoff, DMA mask and separation from other live DMA
/// mappings externally. FREE depends only on the confirmed object identity.
#[inline(never)]
pub(crate) fn encode(
    free: bool,
    pages: [u64; 2],
    method_dma: u64,
    methods: u32,
    engine_index: u32,
    out: &mut [u8],
) -> Option<(u32, usize)> {
    if free {
        let dst = out.get_mut(..size_of_val(&FREE))?;
        header(dst, &FREE);
        return Some((10, dst.len()));
    }
    let (head, params) = out.split_first_chunk_mut::<HEAD>()?;
    Args {
        pages,
        method_dma,
        methods,
        engine_index,
        chid: 0,
        delay: true,
    }
    .write(params.first_chunk_mut::<PARAMS>()?)?;
    header(head, &ALLOC);
    Some((103, HEAD + PARAMS))
}

fn read<const N: usize>(data: &[u8], offset: usize) -> Option<[u8; N]> {
    data.get(offset..)?.first_chunk::<N>().copied()
}

// Check the original private request as well as the response. A matching
// pair of corrupted payloads must not enable an alternate class or flags.
fn canonical(params: &[u8; PARAMS]) -> Option<()> {
    let args = Args {
        pages: [
            u64::from_le_bytes(read(params, 144)?),
            u64::from_le_bytes(read(params, 168)?),
        ],
        method_dma: u64::from_le_bytes(read(params, 216)?),
        methods: u32::from_le_bytes(read(params, 224)?),
        engine_index: u32::from_le_bytes(read(params, 128)?).checked_sub(COPY0)?,
        chid: 0,
        delay: true,
    };
    (args.valid()
        && params
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .all(|(i, v)| u32::from_le_bytes(*v) == args.word(i * 4)))
    .then_some(())
}

/// After validating the pending MQ sequence, VRPC function and RPC result,
/// supply the exact encoded request (not the whole scratch page). A received
/// FREE can have no payload. ALLOC needs at least the complete RM header.
/// The GA102 R535 ALLOC response updates cid and hPhysChannelGroup
/// (parameter offsets 132 and 240). Never use either as our FREE target.
#[inline(never)]
pub(crate) fn reply(free: bool, request: &[u8], data: &[u8]) -> Option<u32> {
    let (expected, status): (&[u32], usize) = if free {
        if request.len() != size_of_val(&FREE) {
            return None;
        }
        (&FREE, 3)
    } else {
        let params = request.get(HEAD..)?.try_into().ok()?;
        canonical(params)?;
        (&ALLOC, 4)
    };
    let size = size_of_val(expected);
    for (v, &want) in request.as_chunks::<4>().0.iter().zip(expected) {
        if u32::from_le_bytes(*v) != want {
            return None;
        }
    }
    if free && data.is_empty() {
        return Some(0);
    }
    if data.len() != size && data.len() != request.len() {
        return None;
    }
    let mut result = None;
    for (i, (sent, received)) in request
        .as_chunks::<4>()
        .0
        .iter()
        .zip(data.as_chunks::<4>().0)
        .enumerate()
    {
        if i == status {
            result = Some(u32::from_le_bytes(*received));
        } else if !free && (i == (HEAD + 132) / 4 || i == (HEAD + 240) / 4) {
            // Firmware outputs only. canonical() requires zero in the request.
            continue;
        } else if sent != received {
            return None;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGES: [u64; 2] = [0x1_8000_0000, 0x1_8000_1000];
    const DMA: u64 = 0x4567_1010_0000;

    fn alloc() -> [u8; 392] {
        let mut b = [0xa5; 392];
        assert_eq!(
            encode(false, PAGES, DMA, 20480, 2, &mut b),
            Some((103, 392))
        );
        b
    }

    #[test]
    fn r535_chid_zero_delayed_alloc_matches_every_byte() {
        // Offsets independently calculated from rpc_gsp_rm_alloc_v03_00
        // and NV_CHANNEL_ALLOC_PARAMS, including the 32-byte RM header.
        let mut expected = [0; 392];
        for (off, value) in [
            (0, 0xc1d0_0001u32),
            (4, 0xde1d_0000),
            (8, 0xf1f0_0000),
            (12, 0xc56f),
            (20, 360),
            (40, 0x4020_1000),
            (44, 0x80),
            (48, 512),
            (52, 0x20_0040),
            (60, 0x90f1_0000),
            (160, 11),
            (176, 0x8000_0000),
            (180, 1),
            (184, 4096),
            (192, 2),
            (196, 1),
            (200, 0x8000_1000),
            (204, 1),
            (208, 512),
            (216, 2),
            (220, 1),
            (224, 0x8000_0000),
            (228, 1),
            (232, 512),
            (240, 2),
            (244, 1),
            (248, 0x1010_0000),
            (252, 0x4567),
            (256, 20480),
            (264, 1),
            (276, 0x14),
        ] {
            expected[off..off + 4].copy_from_slice(&value.to_le_bytes());
        }
        assert_eq!(alloc(), expected);
        let mut b = [0x55; 512];
        assert_eq!(
            encode(false, PAGES, DMA, 20480, 2, &mut b),
            Some((103, 392))
        );
        assert_eq!(&b[..392], &expected);
        assert_eq!(&b[392..], &[0x55; 120]);
    }

    #[test]
    fn invalid_allocations_and_short_buffers_leave_all_bytes_untouched() {
        let mut b = [0x55; 392];
        for (pages, dma, size, index) in [
            ([PAGES[0]; 2], DMA, 1, 0),
            ([0, PAGES[1]], DMA, 1, 0),
            ([0xff000, PAGES[1]], DMA, 1, 0),
            ([PAGES[0], PAGES[1] + 1], DMA, 1, 0),
            ([PAGES[0], 1 << 37], DMA, 1, 0),
            ([u64::MAX - 4095, PAGES[1]], DMA, 1, 0),
            (PAGES, 0, 1, 0),
            (PAGES, DMA + 1, 1, 0),
            (PAGES, 1 << 47, 1, 0),
            (PAGES, (1 << 47) - 4096, 4097, 0),
            (PAGES, u64::MAX - 4095, 65536, 0),
            (PAGES, DMA, 0, 0),
            (PAGES, DMA, 65537, 0),
            (PAGES, DMA, 1, 10),
            (PAGES, DMA, 1, u32::MAX),
        ] {
            assert_eq!(encode(false, pages, dma, size, index, &mut b), None);
            assert_eq!(b, [0x55; 392]);
        }
        assert_eq!(encode(false, PAGES, DMA, 1, 0, &mut b[..391]), None);
        assert_eq!(encode(true, PAGES, DMA, 1, 0, &mut b[..15]), None);
        assert_eq!(b, [0x55; 392]);
    }

    #[test]
    fn highest_dma_page_and_all_r535_copy_indices_are_exact() {
        let mut b = [0u8; 392];
        for index in 0..10 {
            for size in [1u32, 4095, 4096, 20480, 65536] {
                let dma = (1u64 << 47) - u64::from(size).next_multiple_of(4096);
                let pages = [1 << 20, (1 << 37) - 4096];
                assert_eq!(
                    encode(false, pages, dma, size, index, &mut b),
                    Some((103, 392))
                );
                assert_eq!(&b[160..164], &(index + 9).to_le_bytes());
                assert_eq!(&b[248..256], &dma.to_le_bytes());
                assert_eq!(&b[256..264], &u64::from(size).to_le_bytes());
                assert_eq!(reply(false, &b, &b), Some(0));
            }
        }
    }

    #[test]
    fn only_a_correlated_alloc_header_or_complete_echo_can_return_status() {
        let req = alloc();
        let mut data = req;
        for status in [0u32, 0x56, 0x1234_5678, u32::MAX] {
            data[16..20].copy_from_slice(&status.to_le_bytes());
            assert_eq!(reply(false, &req, &data), Some(status));
            assert_eq!(reply(false, &req, &data[..32]), Some(status));
        }
        for len in 0..392 {
            if len != 32 {
                assert_eq!(reply(false, &req, &req[..len]), None);
            }
            assert_eq!(reply(false, &req[..len], &req), None);
        }
        let mut oversized = [0; 396];
        oversized[..392].copy_from_slice(&req);
        assert_eq!(reply(false, &req, &oversized), None);
        assert_eq!(reply(false, &oversized, &req), None);
        assert_eq!(reply(false, &req, &[0; 32]), None);
        assert_eq!(reply(true, &req, &[]), None);
    }

    #[test]
    fn reject_changed_identity_flags_descriptors_and_reserved_bytes() {
        let req = alloc();
        for i in 0..392 {
            if (16..20).contains(&i) {
                continue;
            }
            let mut bad = req;
            bad[i] ^= 1;
            let output = (164..168).contains(&i) || (272..276).contains(&i);
            assert_eq!(
                reply(false, &req, &bad),
                output.then_some(0),
                "response byte {i}"
            );
            assert_eq!(reply(false, &bad, &req), None, "request byte {i}");
        }
        let mut assigned = req;
        assigned[164..168].copy_from_slice(&0x10008u32.to_le_bytes());
        assigned[272..276].copy_from_slice(&0x55AAu32.to_le_bytes());
        assert_eq!(reply(false, &req, &assigned), Some(0));
        assigned[168] = 2;
        assert_eq!(reply(false, &req, &assigned), None);
        // Even a matching echo cannot authorize changed immutable fields.
        for i in [
            0, 4, 8, 12, 16, 20, 24, 28, 40, 44, 48, 52, 60, 164, 176, 200, 224, 248, 260, 272,
            276, 391,
        ] {
            let mut bad = req;
            bad[i] ^= 1;
            assert_eq!(reply(false, &bad, &bad), None, "mirrored byte {i}");
        }
        let mut scheduled = req;
        scheduled[52] = 0;
        assert_eq!(reply(false, &scheduled, &scheduled), None);
    }

    #[test]
    fn free_uses_the_fixed_child_even_if_alloc_arguments_are_unavailable() {
        let mut out = [0xff; 32];
        assert_eq!(
            encode(true, [0, 0], 0, 0, u32::MAX, &mut out),
            Some((10, 16))
        );
        let req = &out[..16];
        assert_eq!(
            req,
            &[1, 0, 0xd0, 0xc1, 0, 0, 0, 0, 0, 0, 0xf0, 0xf1, 0, 0, 0, 0]
        );
        assert_eq!(&out[16..], &[0xff; 16]);
        assert_eq!(reply(true, req, &[]), Some(0));
        assert_eq!(reply(true, req, req), Some(0));
        let mut data = req.to_vec();
        data[12..].copy_from_slice(&0x56u32.to_le_bytes());
        assert_eq!(reply(true, req, &data), Some(0x56));
        for i in 0..16 {
            data[i] ^= 1;
            if i < 12 {
                assert_eq!(reply(true, req, &data), None);
            }
            assert_eq!(reply(true, &data, &[]), None);
            data[i] ^= 1;
        }
        for n in 1..16 {
            assert_eq!(reply(true, req, &req[..n]), None);
        }
        assert_eq!(reply(false, req, req), None);
        assert_eq!(reply(true, req, &out), None);
    }
}
