// SPDX-License-Identifier: GPL-2.0-only
//! Final consistency check of the private GA10x cold-boot DMA layout.
//! No address is dereferenced and no device-visible bytes are written.
use super::{FANOUT, PAGE, PAGES, SET, TABLES, Workspace, unique, wpr};
use crate::gsp::libos::BYTES;

const STAGING: usize = 7; // five bootloader pages, signature, metadata
const LIBOS: usize = BYTES / PAGE;
const _: () = assert!(BYTES.is_multiple_of(PAGE) && PAGES + STAGING + LIBOS < SET / 2);

// Pinned linux-firmware GA102 535.113.01 (docs/ga10x.md). This is the file
// offset of .fwsignature_ga10x, distinct from its staged DMA address.
const SIGNATURE: usize = 0x0244_b04b;
// bootloader descriptor +48, +40, +32, checked by ga10x::bin_layout.
const MONITOR: [u64; 3] = [6144, 2048, 0];

// Both the radix tables and the initial metadata are zero-padded LE64.
fn exact(encoded: &[u64], expected: &[u64]) -> bool {
    let Some((words, padding)) = encoded.split_at_checked(expected.len()) else {
        return false;
    };
    words
        .iter()
        .zip(expected)
        .all(|(&v, &e)| u64::from_le(v) == e)
        && padding.iter().all(|&v| v == 0)
}

fn check(
    w: &mut Workspace,
    staging: u64,
    libos: u64,
    mask: u64,
    metadata: &[u64; FANOUT],
) -> Option<()> {
    if mask < PAGE as u64 - 1
        || mask & mask.wrapping_add(1) != 0
        || w.signature != SIGNATURE
        || !exact(&w.tables[..FANOUT], &w.dma[1..2])
        || !exact(&w.tables[FANOUT..2 * FANOUT], &w.dma[2..TABLES])
        || !exact(&w.tables[2 * FANOUT..], &w.dma[TABLES..])
    {
        return None;
    }

    // All live allocations share one DMA address space. Rebuild the set
    // independently of any prior build or unsuccessful verification.
    w.seen.fill(0);
    for &page in &w.dma {
        unique(page, mask, &mut w.seen)?;
    }
    for (base, pages) in [(staging, STAGING), (libos, LIBOS)] {
        for i in 0..pages {
            let page = base.checked_add((i * PAGE) as u64)?;
            unique(page, mask, &mut w.seen)?;
        }
    }

    // Reuse the WPR placement rules. The caller supplies measured FB and VGA
    // extents at WPR preparation time. Here we verify internal consistency.
    let word = |i: usize| u64::from_le(metadata[i]);
    let monitor = [word(6), word(7), word(8)];
    if monitor != MONITOR {
        return None;
    }
    let expected = wpr::initial(word(22), word(23), w.dma[0], staging, monitor)?;
    exact(metadata, &expected).then_some(())
}

/// Call before publication, with the workspace and cold WPR page owned
/// exclusively by the host. Only the scratch set changes. LibOS has no WPR
/// field, so its contents must pass the separate LibOS image verifier.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_ga10x_link(
    w: &mut Workspace,
    staging: u64,
    libos: u64,
    mask: u64,
    metadata: &[u64; 512],
) -> i32 {
    if check(w, staging, libos, mask, metadata).is_some() {
        0
    } else {
        -22
    }
}

// One complete address census, including the cold RPC/WPR area and every
// channel root, directory, guard backing and data page on this device.
#[unsafe(no_mangle)]
pub extern "C" fn gcl_ga10x_link_channels(
    w: &mut Workspace,
    staging: u64,
    libos: u64,
    mask: u64,
    metadata: &[u64; 512],
    bases: &[u64; 32],
    count: u32,
) -> i32 {
    const N: usize = crate::queue::channel::stage::PAGES;
    const _: () = assert!(PAGES + STAGING + LIBOS + 32 * N < SET / 2);
    if count == 0 || count > 32 || check(w, staging, libos, mask, metadata).is_none() {
        return -22;
    }
    for (i, &base) in bases.iter().enumerate() {
        if i >= count as usize {
            if base != 0 {
                return -22;
            }
            continue;
        }
        for n in 0..N {
            let Some(addr) = base.checked_add((n * PAGE) as u64) else {
                return -22;
            };
            if unique(addr, mask, &mut w.seen).is_none() {
                return -22;
            }
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::super::{DATA, build, scatter};
    use super::*;

    const STAGE: u64 = 0x4000_0000;
    const LOGS: u64 = 0x5000_0000;
    const MASK: u64 = (1 << 47) - 1;
    const P: u64 = PAGE as u64;

    fn workspace() -> Box<Workspace> {
        let mut w = Box::<Workspace>::new_uninit();
        // SAFETY: every field is an integer or an array of integers.
        let mut w = unsafe {
            w.as_mut_ptr().write_bytes(0, 1);
            w.assume_init()
        };
        w.signature = SIGNATURE;
        w.dma.copy_from_slice(&scatter());
        build(&w.dma, MASK, &mut w.tables, &mut w.seen).unwrap();
        w
    }

    fn wpr_page(root: u64, staging: u64) -> [u64; 512] {
        let fb = 24u64 << 30;
        let words = wpr::initial(fb, fb - (1 << 20), root, staging, MONITOR).unwrap();
        let mut page = [0; 512];
        page[..words.len()].copy_from_slice(&words.map(u64::to_le));
        page
    }

    #[test]
    fn channel_ranges_reject_overlap_with_each_other_and_cold_allocations() {
        let mut w = workspace();
        let meta = wpr_page(w.dma[0], STAGE);
        let root = w.dma[0];
        let start = 0x3000_0000_0000;
        let mut list = [0; 32];
        list[0] = start;
        list[1] = start + 11 * P;
        let mut link = |list: &[u64; 32], n| {
            gcl_ga10x_link_channels(&mut w, STAGE, LOGS, MASK, &meta, list, n)
        };
        assert_eq!(link(&list, 2), 0);
        for n in [0, 1, 3, 33] {
            assert_ne!(link(&list, n), 0);
        }
        for bad in [
            start + 10 * P,
            root,
            STAGE - 10 * P,
            LOGS + 178 * P,
            MASK + 1 - P,
        ] {
            list[1] = bad;
            assert_ne!(link(&list, 2), 0);
        }
        for (i, addr) in list.iter_mut().enumerate() {
            *addr = start + 11 * P * i as u64;
        }
        assert_eq!(link(&list, 32), 0);
    }

    #[test]
    fn linked_layout_is_repeatable_and_only_scratch_changes() {
        let mut w = workspace();
        let dma = w.dma.to_vec();
        let tables = w.tables.to_vec();
        let page = wpr_page(dma[0], STAGE);
        assert_eq!(u64::from_le(page[11]), 0x5_f580_0000);
        assert_eq!(u64::from_le(page[9]), STAGE + 5 * P);
        assert_eq!(LIBOS, 179);
        for libos in [STAGE + 7 * P, STAGE - BYTES as u64, LOGS] {
            w.seen.fill(u64::MAX);
            assert_eq!(gcl_ga10x_link(&mut w, STAGE, libos, MASK, &page), 0);
            assert_eq!(w.seen.iter().filter(|&&v| v != 0).count(), PAGES + 7 + 179);
            assert_eq!(w.dma.as_slice(), dma);
            assert_eq!(w.tables.as_slice(), tables);
            assert_eq!(w.signature, SIGNATURE);
        }
    }

    #[test]
    fn radix_edges_padding_and_stale_wpr_are_rejected() {
        let mut w = workspace();
        let mut m = wpr_page(w.dma[0], STAGE);
        // Corrupt a pointer or a reserved entry at each level. Use another
        // valid DMA address, so checking address ranges alone cannot pass.
        for i in [
            0,
            1,
            FANOUT - 1,
            FANOUT,
            FANOUT + TABLES - 3,
            FANOUT + TABLES - 2,
            2 * FANOUT - 1,
            2 * FANOUT,
            3 * FANOUT - 1,
            3 * FANOUT,
            2 * FANOUT + DATA - 1,
            2 * FANOUT + DATA,
            TABLES * FANOUT - 1,
        ] {
            let old = w.tables[i];
            w.tables[i] = w.dma[0].to_le();
            assert_eq!(
                gcl_ga10x_link(&mut w, STAGE, LOGS, MASK, &m),
                -22,
                "PTE {i}"
            );
            assert_eq!(w.tables[i], w.dma[0].to_le());
            w.tables[i] = old;
        }
        for i in 0..512 {
            m[i] ^= 1u64.to_le();
            assert_eq!(
                gcl_ga10x_link(&mut w, STAGE, LOGS, MASK, &m),
                -22,
                "WPR {i}"
            );
            m[i] ^= 1u64.to_le();
        }
        for bad in [0, SIGNATURE - 1, usize::MAX] {
            w.signature = bad;
            assert_eq!(gcl_ga10x_link(&mut w, STAGE, LOGS, MASK, &m), -22);
        }
        w.signature = SIGNATURE;
        assert_eq!(gcl_ga10x_link(&mut w, STAGE, LOGS, MASK, &m), 0);
    }

    #[test]
    fn coherent_aliases_are_rejected_even_with_matching_pointers() {
        let mut w = workspace();
        let m = wpr_page(w.dma[0], STAGE);
        for addr in [
            w.dma[0],
            w.dma[1],
            w.dma[TABLES - 1],
            w.dma[TABLES],
            w.dma[PAGES - 2],
            STAGE,
            STAGE + 5 * P,
            STAGE + 6 * P,
            LOGS,
            LOGS + 49 * P,
            LOGS + 178 * P,
            0,
            1,
            MASK + 1,
        ] {
            // Keep the leaf consistent with its payload slot.
            w.dma[PAGES - 1] = addr;
            w.tables[2 * FANOUT + DATA - 1] = addr.to_le();
            assert_eq!(gcl_ga10x_link(&mut w, STAGE, LOGS, MASK, &m), -22);
        }
        let mut w = workspace();
        for addr in [STAGE - 178 * P, STAGE, STAGE + 6 * P, w.dma[0] - 178 * P] {
            assert_eq!(gcl_ga10x_link(&mut w, STAGE, addr, MASK, &m), -22);
        }
        assert_eq!(gcl_ga10x_link(&mut w, STAGE, LOGS, MASK, &m), 0);
    }

    #[test]
    fn every_dma_extent_includes_the_last_byte_and_rejects_wrap() {
        let mut w = workspace();
        let m = wpr_page(w.dma[0], STAGE);
        for mask in [0, u32::MAX as u64, MASK ^ (1 << 17)] {
            assert_eq!(gcl_ga10x_link(&mut w, STAGE, LOGS, mask, &m), -22);
        }
        for bad in [0, 1, STAGE + 1] {
            let page = wpr_page(w.dma[0], bad);
            assert_eq!(gcl_ga10x_link(&mut w, bad, LOGS, MASK, &page), -22);
            assert_eq!(gcl_ga10x_link(&mut w, STAGE, bad, MASK, &m), -22);
        }
        for mask in [MASK, u64::MAX] {
            let high = mask - (BYTES as u64 - 1);
            assert_eq!(gcl_ga10x_link(&mut w, STAGE, high, mask, &m), 0);
            assert_eq!(gcl_ga10x_link(&mut w, STAGE, high + P, mask, &m), -22);
            for (staging, status) in [(mask - (7 * P - 1), 0), (mask - (6 * P - 1), -22)] {
                let page = wpr_page(w.dma[0], staging);
                assert_eq!(gcl_ga10x_link(&mut w, staging, LOGS, mask, &page), status);
            }
        }
    }

    #[test]
    #[ignore = "requires GCL_GA10X_FW_DIR with uncompressed linux-firmware files"]
    fn pinned_offsets_match_firmware_files() {
        use super::super::gcl_ga10x_radix;
        use crate::ga10x::{bin_layout, le32, rm_layout};
        let dir = std::path::PathBuf::from(std::env::var_os("GCL_GA10X_FW_DIR").unwrap());
        let image = std::fs::read(dir.join("gsp-535.113.01.bin")).unwrap();
        let loader = std::fs::read(dir.join("bootloader-535.113.01.bin")).unwrap();
        assert_eq!(rm_layout(&image), Some((64, SIGNATURE)));
        bin_layout(&loader, 3).unwrap();
        assert_eq!(
            [48, 40, 32].map(|off| u64::from(le32(&loader, 24 + off).unwrap())),
            MONITOR
        );

        // Exercise the EDU profile with real ELF sections and simulated
        // 32-bit DMA addresses. The 24 GiB FB fixture is a separate space.
        let mut w = workspace();
        let mask = u64::from(u32::MAX);
        for addr in &mut w.dma {
            *addr = (*addr & mask) + 0x2000_0000;
        }
        w.signature = 0;
        // SAFETY: image and workspace are live, disjoint host allocations.
        let start = unsafe {
            gcl_ga10x_radix(
                image.as_ptr(),
                image.len(),
                &mut *w,
                size_of::<Workspace>(),
                mask,
            )
        };
        assert_eq!(start, 64);
        let page = wpr_page(w.dma[0], STAGE);
        assert_eq!(gcl_ga10x_link(&mut w, STAGE, LOGS, mask, &page), 0);
    }
}
