// SPDX-License-Identifier: GPL-2.0-only
//! Initial (non-resume, non-VF) GspFwWprMeta for GA10x / R535.113.01.
//! The caller supplies a measured VRAM extent and VGA workspace start.
//! BAR size must never be substituted for physical VRAM size.
//! No PCI writes. All placement arithmetic is relative to the start of VRAM.

use super::super::{BL_BYTES, bin_header, bin_layout, le32};
use super::{IMAGE_BYTES, Workspace};

const K: u64 = 1024;
const M: u64 = K * K;
const G: u64 = K * M;
const PAGE: u64 = 4096;
const BOOT: u64 = 5 * PAGE;
const MAGIC: u64 = 0xdc3a_ae21_371a_60b3;
const _: () = assert!(BL_BYTES as u64 == 108 + BOOT);

// Nouveau v6.14 ga102_fb_vidmem_size and tu102_gsp_vga_workspace_addr.
// Keep the source of the lower boundary explicit. A fallback is not a
// measured VGA base and no variant is a grant to access protected VRAM.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_ga102_bounds(mib: u32, fuse: u32, vga: u32, out: &mut [u64; 2]) -> u32 {
    *out = [0; 2];
    let bad = |word: u32| word == u32::MAX || word >> 20 == 0xbad;
    if !(1..=1 << 20).contains(&mib) || bad(fuse) || bad(vga) {
        return 0;
    }
    let fb = u64::from(mib) * M;
    let base = fb - M;
    let (source, start) = if fuse & 1 != 0 {
        if vga != 0 {
            return 0;
        }
        (1, base)
    } else if vga & 8 == 0 {
        (2, base)
    } else {
        let candidate = u64::from(vga & 0xffff_ff00) << 8;
        if candidate < base {
            (3, fb - 128 * K)
        } else {
            (4, candidate)
        }
    };
    if start >= fb || initial(fb, start, PAGE, 2 * PAGE, [6144, 2048, 0]).is_none() {
        return 0;
    }
    *out = [fb, start];
    source
}

#[repr(C)]
pub struct Request {
    fb: u64,
    vga_start: u64,
    staging: u64, // [5 pages of boot payload][signature][metadata]
    mask: u64,
    metadata: [u64; 512],
}

fn below(top: u64, size: u64, align: u64) -> Option<u64> {
    Some(top.checked_sub(size)? & !(align - 1))
}

/// The first 25 words are initialized. Boot count, partition fields, VF
/// count, padding, verified and the rest of the page must all stay zero.
pub(super) fn initial(
    fb: u64,
    vga: u64,
    root: u64,
    staging: u64,
    monitor: [u64; 3],
) -> Option<[u64; 25]> {
    if fb == 0 || fb > 1 << 48 || (fb | vga) & (PAGE - 1) != 0 {
        return None;
    }
    let workspace = fb.checked_sub(vga)?;
    if workspace == 0 || workspace > M {
        return None;
    }
    let end = vga & !(128 * K - 1);
    let frts = end.checked_sub(M)?;
    let boot = below(frts, BOOT, PAGE)?;
    let image = below(boot, IMAGE_BYTES as u64, 64 * K)?;
    // GA10x carveout 20 MiB, base 8 MiB and 2048 clients x 48 KiB.
    let per_fb = fb.div_ceil(G).checked_mul(96 * K)?.div_ceil(M);
    let requested = (124 + per_fb).max(84).checked_mul(M)?;
    let heap = below(image, requested, M)?;
    let heap_size = (image - heap) & !(M - 1);
    let start = below(heap, 256, M)?;
    let first_reserved = start.checked_sub(M)?;
    if first_reserved == 0 || heap_size < requested {
        return None;
    }
    let [code, data, manifest] = monitor;
    Some([
        MAGIC,
        1,
        root,
        IMAGE_BYTES as u64,
        staging,
        BOOT,
        code,
        data,
        manifest,
        staging.checked_add(BOOT)?,
        PAGE,
        first_reserved,
        first_reserved,
        M,
        start,
        heap,
        heap_size,
        image,
        boot,
        frts,
        M,
        end,
        fb,
        vga,
        workspace,
    ])
}

fn prepare(req: &mut Request, dma: &[u64], monitor: [u64; 3]) -> Option<u64> {
    req.metadata.fill(0);
    let last = req.staging.checked_add(7 * PAGE - 1)?;
    if req.staging == 0
        || req.staging & (PAGE - 1) != 0
        || last > req.mask
        || req.mask & req.mask.wrapping_add(1) != 0
        || dma.len() != super::PAGES
    {
        return None;
    }
    // The Radix3 builder has already proved uniqueness. Independently
    // reject overlap with every additional page and check this DMA mask.
    for &addr in dma {
        if addr == 0
            || addr & (PAGE - 1) != 0
            || addr | (PAGE - 1) > req.mask
            || (req.staging..=last).contains(&addr)
        {
            return None;
        }
    }
    let root = *dma.first()?;
    let words = initial(req.fb, req.vga_start, root, req.staging, monitor)?;
    for (dst, src) in req.metadata.iter_mut().zip(words) {
        *dst = src.to_le();
    }
    Some(words[11])
}

/// Return the first reserved byte of VRAM, or zero on rejection. Only
/// successful requests can be copied into the last coherent staging page.
///
/// # Safety
/// The exclusive request and immutable workspace are disjoint, initialized
/// CPU memory, and Radix3 construction has completed. The pinned loader
/// allocation remains readable for the duration of the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_ga10x_wpr(
    w: &Workspace,
    req: &mut Request,
    loader: *const u8,
    len: usize,
) -> u64 {
    req.metadata.fill(0);
    if w.signature == 0
        || loader.is_null()
        || len != BL_BYTES
        || (loader as usize).checked_add(len).is_none()
    {
        return 0;
    }
    // SAFETY: fixed size and lifetime guaranteed by the kernel transport.
    let bytes = unsafe { core::slice::from_raw_parts(loader, len) };
    if !bin_header(bytes) || bin_layout(bytes, 3).is_none() {
        return 0;
    }
    let (Some(code), Some(data), Some(manifest)) = (
        le32(bytes, 24 + 48),
        le32(bytes, 24 + 40),
        le32(bytes, 24 + 32),
    ) else {
        return 0;
    };
    prepare(req, &w.dma, [code.into(), data.into(), manifest.into()]).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESC: [u64; 3] = [6144, 2048, 0];

    #[test]
    fn ga102_workspace_reports_the_origin_and_retains_high_bits() {
        let mut out = [0; 2];
        for mb in [4092, 8188, 12288, 24576, 49152] {
            let fb = u64::from(mb) * M;
            let reg = ((fb - 256 * K) >> 8) as u32 | 8;
            for (fuse, vga, mode, size) in [
                (1, 0, 1, M),
                (0, 0, 2, M),
                (0, 8, 3, 128 * K),
                (0, reg, 4, 256 * K),
                (0, reg & !8, 2, M),
            ] {
                assert_eq!(gcl_ga102_bounds(mb, fuse, vga, &mut out), mode);
                assert_eq!(out, [fb, fb - size]);
            }
        }
    }

    #[test]
    fn ga102_bounds_reject_fault_words_and_impossible_placements() {
        for (mib, fuse, vga) in [
            (0, 0, 0),
            (1, 0, 0),
            (u32::MAX, 0, 0),
            (24576, 0xbadf_5040, 0),
            (24576, 0, u32::MAX),
            (24576, 0, 0xbad0_1111),
            (8192, 0, 0x0200_0008),
            (8192, 1, 8),
            (8192, 0, 0x0200_0108),
        ] {
            let mut out = [u64::MAX; 2];
            assert_eq!(gcl_ga102_bounds(mib, fuse, vga, &mut out), 0);
            assert_eq!(out, [0; 2]);
        }
    }

    #[test]
    fn pinned_24_gib_initial_metadata_has_exact_wire_order() {
        let dma = super::super::scatter();
        let mut req = Request {
            fb: 24 * G,
            vga_start: 24 * G - M,
            staging: 0x4000_0000,
            mask: (1 << 47) - 1,
            metadata: [u64::MAX; 512],
        };
        assert_eq!(prepare(&mut req, &dma, DESC), Some(0x5_f580_0000));
        let expected = [
            MAGIC,
            1,
            0x1_0000_0000,
            38_043_648,
            0x4000_0000,
            20480,
            6144,
            2048,
            0,
            0x4000_5000,
            4096,
            0x5_f580_0000,
            0x5_f580_0000,
            M,
            0x5_f590_0000,
            0x5_f5a0_0000,
            127 * M,
            0x5_fd9b_0000,
            0x5_ffdf_b000,
            0x5_ffe0_0000,
            M,
            0x5_fff0_0000,
            24 * G,
            24 * G - M,
            M,
        ];
        assert_eq!(req.metadata[..25], expected.map(u64::to_le));
        assert!(req.metadata[25..].iter().all(|&v| v == 0));
    }

    #[test]
    fn capacity_boundaries_and_staging_aliases_fail_closed() {
        let dma = super::super::scatter();
        let mut req = Request {
            fb: 8 * G,
            vga_start: 8 * G - M,
            staging: 0,
            mask: u64::MAX,
            metadata: [1; 512],
        };
        for addr in [
            0,
            1,
            0xffff_ffff_ffff_f000,
            dma[0],
            dma[10] - PAGE,
            dma[9288] - 6 * PAGE,
        ] {
            req.staging = addr;
            assert_eq!(prepare(&mut req, &dma, DESC), None);
            assert!(req.metadata.iter().all(|&v| v == 0));
        }
        req.staging = 0x1000_0000;
        req.mask = 0xffff_ffff;
        assert_eq!(prepare(&mut req, &dma, DESC), None);
        for (fb, vga) in [
            (0, 0),
            (128 * M, 127 * M),
            (166 * M, 165 * M),
            (G, G),
            (G, G + M),
            (G, G - M - 1),
            (G, G - 2 * M),
            (u64::MAX, u64::MAX - M),
        ] {
            assert!(initial(fb, vga, 1, 1, DESC).is_none());
        }
    }

    #[test]
    fn different_vram_extents_and_vga_limits_preserve_non_overlap() {
        for gb in 1..=128 {
            for workspace in [M, 128 * K, 192 * K, 256 * K] {
                let fb = gb * G;
                let vga = fb - workspace;
                let m = initial(fb, vga, PAGE, PAGE * 3, DESC).unwrap();
                assert_eq!(m[11] + M, m[14]);
                assert_eq!(m[14] + M, m[15]);
                assert_eq!(m[16], (124 + (gb * 96).div_ceil(1024)) * M);
                assert!(m[15] + m[16] <= m[17] && m[17] + m[3] <= m[18]);
                assert!(m[18] + m[5] <= m[19] && m[19] + m[20] == m[21]);
                assert!(m[21] <= vga && m[23] + m[24] == fb);
                assert_eq!(m[21] % (128 * K), 0);
            }
        }
    }
}
