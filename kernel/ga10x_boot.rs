// SPDX-License-Identifier: GPL-2.0-only
//! Host construction of the R535 GSP radix-3 image. No MMIO or boot.
//! Input order is root, intermediate, leaves, payload in logical image order.
//! Entries are little-endian device addresses, never CPU or PFN values.

#[path = "ga10x_link.rs"]
mod link;
#[path = "ga10x_wpr.rs"]
mod wpr;

const PAGE: usize = 4096;
const FANOUT: usize = PAGE / 8;
pub(super) const IMAGE_BYTES: usize = 38_043_648;
const DATA: usize = IMAGE_BYTES / PAGE;
const LEAVES: usize = DATA.div_ceil(FANOUT);
const TABLES: usize = LEAVES + 2;
const PAGES: usize = TABLES + DATA;
const SET: usize = 32768;
const _: () = assert!(IMAGE_BYTES.is_multiple_of(PAGE) && LEAVES <= FANOUT && PAGES < SET / 2);

/// Heap allocated by the transport. No large allocations on the kernel stack.
/// The fixed layout covers exactly the pinned image. The root stays private
/// until the caller has copied and checked every table and every payload page.
#[repr(C)]
pub struct Workspace {
    dma: [u64; PAGES],
    tables: [u64; TABLES * FANOUT],
    seen: [u64; SET],
    signature: usize,
}

fn unique(address: u64, mask: u64, seen: &mut [u64]) -> Option<()> {
    if address == 0 || address & (PAGE as u64 - 1) != 0 || address | (PAGE as u64 - 1) > mask {
        return None;
    }
    // Addresses come exclusively from the kernel DMA allocator. No sorted
    // order, identity translation or contiguity is assumed.
    let hash = (address >> 12).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let mut slot = (hash >> (64 - SET.trailing_zeros())) as usize;
    for _ in 0..SET {
        let entry = seen.get_mut(slot)?;
        if *entry == address {
            return None;
        }
        if *entry == 0 {
            *entry = address;
            return Some(());
        }
        slot = (slot + 1) & (SET - 1);
    }
    None
}

fn build(dma: &[u64], mask: u64, out: &mut [u64], seen: &mut [u64]) -> Option<()> {
    if dma.len() != PAGES
        || out.len() != TABLES * FANOUT
        || seen.len() != SET
        || mask < PAGE as u64 - 1
        || mask & mask.wrapping_add(1) != 0
    {
        return None;
    }
    seen.fill(0);
    for &page in dma {
        unique(page, mask, seen)?;
    }
    // Validate the entire input before touching the tables, including padding.
    out.fill(0);
    *out.first_mut()? = dma.get(1)?.to_le();
    for (i, &page) in dma.get(2..TABLES)?.iter().enumerate() {
        *out.get_mut(FANOUT + i)? = page.to_le();
    }
    for (i, &page) in dma.get(TABLES..)?.iter().enumerate() {
        *out.get_mut(2 * FANOUT + i)? = page.to_le();
    }
    Some(())
}

/// Returns the verified .fwimage offset (always beyond the ELF header), or
/// zero on failure. The caller must independently verify the file digest.
///
/// # Safety
/// The firmware buffer is an immutable initialized allocation of len bytes.
/// The aligned workspace must be initialized, exclusive, and disjoint from
/// the file. It remains allocated throughout the call. No DMA is in flight.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcl_ga10x_radix(
    blob: *const u8,
    len: usize,
    work: *mut Workspace,
    bytes: usize,
    mask: u64,
) -> usize {
    if blob.is_null()
        || len != super::RM_BYTES
        || (blob as usize).checked_add(len).is_none()
        || work.is_null()
        || !work.is_aligned()
        || bytes != core::mem::size_of::<Workspace>()
    {
        return 0;
    }
    // SAFETY: see allocation and aliasing requirements above.
    let (data, w) = unsafe { (core::slice::from_raw_parts(blob, len), &mut *work) };
    if !super::rm_header(data) {
        return 0;
    }
    let Some((offset, signature)) = super::rm_layout(data) else {
        return 0;
    };
    if build(&w.dma, mask, &mut w.tables, &mut w.seen).is_none() {
        return 0;
    }
    w.signature = signature;
    offset
}

#[cfg(test)]
fn scatter() -> Vec<u64> {
    (0..PAGES)
        .map(|i| 0x1_0000_0000 + ((i * 4051 % 16384) as u64 * 8192))
        .collect()
}

#[cfg(test)]
fn walk(dma: &[u64], tables: &[u64]) -> Vec<usize> {
    // Independent, address-based translation. Follow the actual encoded
    // links, including the root and both sides of every leaf boundary.
    let inverse: std::collections::HashMap<u64, usize> =
        dma.iter().enumerate().map(|(i, &d)| (d, i)).collect();
    let lookup = |page: usize, index: usize| inverse[&u64::from_le(tables[page * 512 + index])];
    (0..DATA)
        .map(|i| {
            let middle = lookup(0, i >> 18);
            let leaf = lookup(middle, (i >> 9) & 511);
            lookup(leaf, i & 511)
        })
        .collect()
}

#[cfg(test)]
pub(super) fn verify_fixture(data: &[u8]) {
    let mut w = Box::<Workspace>::new_uninit();
    // SAFETY: all fields are arrays of integers, valid when zero-initialized.
    let mut w = unsafe {
        w.as_mut_ptr().write_bytes(0, 1);
        w.assume_init()
    };
    w.dma.copy_from_slice(&scatter());
    // SAFETY: two disjoint live allocations, exact sizes.
    let offset = unsafe {
        gcl_ga10x_radix(
            data.as_ptr(),
            data.len(),
            &mut *w,
            size_of::<Workspace>(),
            u64::MAX,
        )
    };
    assert_eq!(offset, 64);
    assert_eq!(w.signature, 0x244b04b);
    let image = &data[offset..offset + IMAGE_BYTES];
    let mut storage = vec![0u8; IMAGE_BYTES];
    for (i, page) in walk(&w.dma, &w.tables).into_iter().enumerate() {
        let p = (page - TABLES) * PAGE;
        storage[p..p + PAGE].copy_from_slice(&image[i * PAGE..(i + 1) * PAGE]);
    }
    assert_eq!(storage.as_slice(), image);
    println!(
        "GCL_RADIX_FIXTURE offset={offset} bytes={IMAGE_BYTES} pages={DATA} tables={TABLES} verified=all"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_and_all_unused_entries_are_exact() {
        let dma = scatter();
        let mut out = vec![u64::MAX; TABLES * FANOUT];
        let mut seen = vec![0; SET];
        assert_eq!(build(&dma, (1 << 47) - 1, &mut out, &mut seen), Some(()));
        assert!(walk(&dma, &out).into_iter().eq(TABLES..PAGES));
        for padding in [&out[1..512], &out[512 + 19..1024], &out[1024 + 9288..]] {
            assert!(padding.iter().all(|&v| v == 0));
        }
        assert_eq!((TABLES, DATA, SET), (21, 9288, 32768));
        out[1024 + 512] = out[1024 + 511];
        assert!(!walk(&dma, &out).into_iter().eq(TABLES..PAGES));
    }

    #[test]
    fn invalid_dma_does_not_publish_partial_tables() {
        let mut dma = scatter();
        let mut out = vec![7; TABLES * FANOUT];
        let mut seen = vec![0; SET];
        for invalid in [
            0,
            1,
            0x1234,
            1 << 47,
            dma[0],
            dma[2],
            dma[TABLES],
            dma[PAGES - 2],
        ] {
            dma[PAGES - 1] = invalid;
            assert_eq!(build(&dma, (1 << 47) - 1, &mut out, &mut seen), None);
        }
        let dma = scatter();
        for mask in [0, 0xffff_ffff, 0xffff_fff0_ffff] {
            assert_eq!(build(&dma, mask, &mut out, &mut seen), None);
        }
        assert_eq!(build(&dma[1..], u64::MAX, &mut out, &mut seen), None);
        assert_eq!(build(&dma, u64::MAX, &mut out[1..], &mut seen), None);
        assert_eq!(build(&dma, u64::MAX, &mut out, &mut seen[1..]), None);
        assert!(out.iter().all(|&v| v == 7));
    }
}
