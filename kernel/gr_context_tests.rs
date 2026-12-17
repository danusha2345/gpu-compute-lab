// SPDX-License-Identifier: GPL-2.0-only
use super::*;

const RAW: Sizes = [4096; 8];
const DMA: u64 = 0x47ab_cdef_0000;
const PA: u64 = 0x1_0000_1000;
const BASE: u64 = 0x1_0001_0000;

fn image(buf: &mut [u64], sizes: Sizes, build: u32) -> i32 {
    unsafe {
        gcl_gr_tables(
            buf.as_mut_ptr().cast(),
            size_of_val(buf),
            DMA,
            PA,
            sizes.as_ptr(),
            build,
        )
    }
}

#[test]
fn data_pair_fits_outside_every_context_and_golden_page_at_all_base_offsets() {
    let mut large = RAW;
    large[4] = 2 << 20;
    // Independent page counts through the end of the normal PATCH.
    // The 2 MiB ATTR occupies pages 512..1024, then 4 globals, 12
    // padding pages and the 66-page second MAIN/PATCH pair.
    for (raw, alignment, occupied) in [(RAW, 16, 146), (large, 512, 1106)] {
        let reserve = (occupied + alignment - 1) * PAGE;
        let total = reserve + 261 * PAGE;
        assert_eq!(bytes(raw), Some(reserve));
        for offset in 0..alignment {
            let pa = (1 << 32) + offset * PAGE;
            let pd = pa + reserve;
            let first = pa + ((alignment - offset) % alignment) * PAGE;
            let last = first + occupied * PAGE;
            let src = unsafe { gcl_gr_data_pa(pa, total, raw.as_ptr()) };
            // Offsets 1 and 2 leave zero or one page after PATCH.
            let expected = if matches!(offset, 1 | 2) {
                pa
            } else {
                pd - 2 * PAGE
            };
            assert_eq!(src, expected, "alignment={alignment} offset={offset}");
            assert!(src >= pa && src + 2 * PAGE <= pd);
            assert!(src + 2 * PAGE <= first || src >= last);
        }
    }
}

#[test]
fn ops_pages_fit_exactly_when_either_outer_gap_has_room_after_data() {
    let mut large = RAW;
    large[4] = 2 << 20;
    for (raw, alignment, occupied) in [(RAW, 16, 146), (large, 512, 1106)] {
        let total = (occupied + alignment - 1 + 261) * PAGE;
        for offset in 0..alignment {
            let pa = (1 << 32) + offset * PAGE;
            let pd = pa + total - 261 * PAGE;
            let first = pa + ((alignment - offset) % alignment) * PAGE;
            let last = first + occupied * PAGE;
            let pair = unsafe { gcl_gr_data_pa(pa, total, raw.as_ptr()) };
            for count in 2..=8 {
                let ops = unsafe { gcl_gr_ops_pa(pa, total, raw.as_ptr(), count) };
                let len = u64::from(count) * PAGE;
                let fits = |a| {
                    a >= pa
                        && a + len <= pd
                        && (a + len <= first || a >= last)
                        && (a + len <= pair || a >= pair + 2 * PAGE)
                };
                if ops == 0 {
                    assert!(!(pa..pd).step_by(PAGE as usize).any(fits));
                } else {
                    assert!(ops.is_multiple_of(PAGE) && fits(ops));
                }
            }
        }
    }
}

#[test]
fn ops_reject_invalid_lease_count_and_snapshot() {
    let total = (161 + 261) * PAGE;
    let query = |pa, len, ptr, n| unsafe { gcl_gr_ops_pa(pa, len, ptr, n) };
    for n in [0, 1, 9, u32::MAX] {
        assert_eq!(query(PA, total, RAW.as_ptr(), n), 0);
    }
    for pa in [0, PA + 1, (1 << 37) - total + PAGE, u64::MAX] {
        assert_eq!(query(pa, total, RAW.as_ptr(), 3), 0);
    }
    for len in [0, total - PAGE, total + PAGE, u64::MAX] {
        assert_eq!(query(PA, len, RAW.as_ptr(), 3), 0);
    }
    for ptr in [
        core::ptr::null(),
        RAW.as_ptr().cast::<u8>().wrapping_add(1).cast(),
        core::ptr::without_provenance(usize::MAX - 3),
    ] {
        assert_eq!(query(PA, total, ptr, 3), 0);
    }
    assert_eq!(query(PA, total, [0; 8].as_ptr(), 3), 0);
}

#[test]
fn data_pair_rejects_bad_geometry_and_truncated_or_oversized_reservations() {
    let total = (161 + 261) * PAGE;
    let max = (1 << 37) - total;
    let query = |pa, len, ptr| unsafe { gcl_gr_data_pa(pa, len, ptr) };
    for pa in [1 << 20, max] {
        assert_ne!(query(pa, total, RAW.as_ptr()), 0);
    }
    for pa in [0, (1 << 20) - PAGE, PA + 1, max + PAGE, u64::MAX] {
        assert_eq!(query(pa, total, RAW.as_ptr()), 0);
    }
    for len in [
        0,
        161 * PAGE,
        total - PAGE,
        total - 1,
        total + PAGE,
        u64::MAX,
    ] {
        assert_eq!(query(PA, len, RAW.as_ptr()), 0);
    }
    for ptr in [
        core::ptr::null(),
        RAW.as_ptr().cast::<u8>().wrapping_add(1).cast(),
        core::ptr::without_provenance(usize::MAX - 3),
    ] {
        assert_eq!(query(PA, total, ptr), 0);
    }
    assert_eq!(query(PA, total, [0; 8].as_ptr()), 0);
    let mut raw = RAW;
    raw[4] = 64_176 * 4096;
    let too_large = bytes(raw).unwrap() + 261 * PAGE;
    assert!(too_large > LIMIT);
    assert_eq!(query(PA, too_large, raw.as_ptr()), 0);
}

#[test]
fn raw_gr0_selection_and_zero_diagnostics() {
    let mut params = [0xff; 1600];
    for i in 0..25 {
        params[i * 8..i * 8 + 4].copy_from_slice(&((i as u32) * 513).to_le_bytes());
    }
    let raw = sizes(&params).unwrap();
    assert_eq!(raw, [0, 16, 17, 13, 19, 20, 23, 24].map(|i| i * 513));
    assert_eq!(bytes(raw), None);
    assert_eq!(sizes(&params[..1599]), None);
    assert_eq!(sizes(&[0; 1601]), None);
    for i in 0..8 {
        let mut s = RAW;
        s[i] = 0;
        assert_eq!(bytes(s).is_some(), matches!(i, 5 | 6));
        s[i] = u32::MAX;
        assert_eq!(mapped(s), None);
    }
}

#[test]
fn golden_and_normal_have_distinct_private_buffers_and_golden_only_map() {
    assert_eq!(bytes(RAW), Some(161 * PAGE));
    assert_eq!(mapped(RAW), Some(139));
    for golden in [true, false] {
        let mut actual = [0xff; 560];
        promote(RAW, PA, golden, &mut actual).unwrap();
        // Independent, byte-for-byte reference. 65 pages of MAIN plus
        // eight one-page allocations, padding to page 80, MAIN and PATCH.
        let mut expected = [0u8; 560];
        expected[0] = 1;
        expected[12..16].copy_from_slice(&0xc1d0_0001u32.to_le_bytes());
        expected[16..20].copy_from_slice(&0xf1f0_0000u32.to_le_bytes());
        expected[40] = if golden { 9 } else { 8 };
        for (i, id) in [0u8, 2, 3, 4, 5, 6, 9, 10, 11].into_iter().enumerate() {
            if id == 11 && !golden {
                continue;
            }
            let e = &mut expected[48 + i * 32..48 + (i + 1) * 32];
            let page = match (id, golden) {
                (0, true) => 0,
                (0, false) => 80,
                (2, false) => 145,
                _ => 64 + i as u64,
            };
            if id <= 2 || (golden && id >= 9) {
                e[0..8].copy_from_slice(&(BASE + page * PAGE).to_le_bytes());
                let size = if id == 0 { 65 * PAGE } else { PAGE };
                e[16..24].copy_from_slice(&size.to_le_bytes());
                e[24] = 4;
                e[30] = 1;
            }
            if id == 10 && golden {
                e[31] = 1;
            } else {
                e[8..16].copy_from_slice(&(0x80_6000_0000 + page * PAGE).to_le_bytes());
            }
            e[28] = id;
        }
        assert_eq!(actual, expected);
    }
}

#[test]
fn optional_buffers_raw_size_and_vram_limit() {
    let mut raw = [4097, 37, 24, 21, 33, 0, 0, 1024];
    let mut out = [0; 560];
    let reserve = bytes(raw).unwrap();
    for golden in [true, false] {
        promote(raw, (1 << 37) - reserve, golden, &mut out).unwrap();
        assert_eq!(out[40], if golden { 7 } else { 6 });
        assert_eq!(&out[64..72], &(66 * PAGE).to_le_bytes());
        assert_eq!(&out[96..104], &37u64.to_le_bytes());
        assert_eq!(out[48 + 5 * 32 + 28], 10);
        assert!(out[48 + out[40] as usize * 32..].iter().all(|&x| x == 0));
    }
    let before = out;
    for bad in [0, PA + 1, 1 << 19, (1 << 37) - reserve + PAGE, u64::MAX] {
        assert_eq!(promote(raw, bad, true, &mut out), None);
    }
    assert_eq!(promote(raw, PA, true, &mut out[..559]), None);
    assert_eq!(promote(raw, PA, true, &mut [0; 561]), None);
    raw[4] = LIMIT as u32;
    assert_eq!(promote(raw, PA, true, &mut out), None);
    assert_eq!(out, before);
}

#[test]
fn full_image_privilege_readonly_holes_and_corruption() {
    let mut buf = vec![u64::MAX; TABLE_BYTES / 8];
    assert_eq!(image(&mut buf, RAW, 1), 0);
    assert_eq!(image(&mut buf, RAW, 0), 0);
    assert_eq!(mmu::path(WINDOW), Some([0, 2, 3, 1, 0]));
    assert_eq!(buf[1], ((DMA + 4096) >> 4) | 0xc);
    assert_eq!(buf[0], 0);
    assert!(buf[2..512].iter().all(|&v| v == 0));
    for (i, &word) in buf[512..].iter().enumerate() {
        let flags = match i {
            71 | 72 => 0xe1, // both access maps are PRIV, RO, no atomics
            0..=70 | 80..=145 => 0x21,
            _ => {
                assert_eq!(word, 0);
                continue;
            }
        };
        assert_eq!(word, (6 << 56) | ((BASE + i as u64 * PAGE) >> 4) | flags);
    }
    for (idx, mask) in [
        (0, 1),
        (1, 256),
        (511, 4),
        (512, 32),
        (583, 64),
        (584, 32),
        (585, 1),
        (657, 256),
        (buf.len() - 1, 1),
    ] {
        buf[idx] ^= mask;
        let before = buf[idx];
        assert_eq!(image(&mut buf, RAW, 0), BAD_IMAGE);
        assert_eq!(before, buf[idx]); // verification never repairs
        buf[idx] ^= mask;
    }
    assert_eq!(image(&mut buf, RAW, 0), 0);
}

#[test]
fn many_tables_non_power_of_two_attribute_and_alignment_padding() {
    let raw = [0x22_0000, 65536, 65535, 32768, 0x810123, 0, 0, 8192];
    let plan = Plan::new(raw).unwrap();
    let base = plan.base(PA).unwrap();
    assert_eq!(base, 0x1_0020_0000);
    assert_eq!(plan.buffers[4].va - WINDOW, 1 << 24);
    let mut buf = vec![0; TABLE_BYTES / 8];
    assert_eq!(image(&mut buf, raw, 1), 0);
    assert_eq!(image(&mut buf, raw, 0), 0);
    let mut pages = 0;
    for (i, pt) in buf[512..].chunks_exact(512).enumerate() {
        let count = pt.iter().filter(|&&w| w != 0).count();
        assert_eq!(buf[2 * i], 0);
        if count == 0 {
            assert_eq!(buf[2 * i + 1], 0);
        } else {
            assert_eq!(
                mmu::decode_pde(buf[2 * i + 1]),
                Some((DMA + ((i + 1) as u64) * PAGE, Sys))
            );
        }
        pages += count;
    }
    assert_eq!(mapped(raw), Some(pages as u32));
    let va_page = 1 << 12;
    let attr = (buf[512 + va_page] & ((1 << 33) - 256)) << 4;
    assert_eq!(attr, base + plan.buffers[4].offset);
    assert_eq!(attr % (1 << 21), 0);
    assert!(
        plan.buffers
            .iter()
            .all(|b| base + b.offset + b.size <= PA + plan.reserve)
    );
}

#[test]
fn ffi_rejects_bad_geometry_and_overlap_before_writes() {
    let mut buf = vec![7u64; TABLE_BYTES / 8];
    let ptr = buf.as_mut_ptr().cast::<u8>();
    let test = |p, n, d, a, s| unsafe { gcl_gr_tables(p, n, d, a, s, 1) };
    let raw = RAW.as_ptr();
    for d in [0, DMA + 1, (1 << 47) - TABLE_BYTES as u64 + PAGE, u64::MAX] {
        assert_eq!(test(ptr, TABLE_BYTES, d, PA, raw), INVALID);
    }
    for s in [
        core::ptr::null(),
        ptr.cast(),
        ptr.wrapping_add(TABLE_BYTES - 4).cast(),
        ptr.wrapping_add(1).cast(),
    ] {
        assert_eq!(test(ptr, TABLE_BYTES, DMA, PA, s), INVALID);
    }
    for p in [core::ptr::null_mut(), ptr.wrapping_add(2)] {
        assert_eq!(test(p, TABLE_BYTES, DMA, PA, raw), INVALID);
    }
    assert_eq!(test(ptr, TABLE_BYTES - 8, DMA, PA, raw), INVALID);
    assert_eq!(test(ptr, TABLE_BYTES + 8, DMA, PA, raw), INVALID);
    assert_eq!(test(ptr, TABLE_BYTES, DMA, 0, raw), INVALID);
    assert_eq!(image(&mut buf, RAW, 2), INVALID);
    assert_eq!(image(&mut buf, [0; 8], 1), INVALID);
    assert!(buf.iter().all(|&v| v == 7));
}
