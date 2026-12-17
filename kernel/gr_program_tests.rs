// SPDX-License-Identifier: GPL-2.0-only
//! CPU-only model of the PTX register instructions used by these fixtures.
use super::*;

const DMA: u64 = 0x47ab_cdef_0000;
const MASK: u64 = (1 << 47) - 1;
const CONTEXT: u64 = DMA + 15 * 4096;

fn call(buf: &mut [u64], mode: u32, program: u32) -> i32 {
    // SAFETY: private aligned host storage, simulated disjoint DMA ranges.
    unsafe {
        gcl_gr_program(
            buf.as_mut_ptr().cast(),
            size_of_val(buf),
            DMA,
            MASK,
            mode,
            program,
            CONTEXT,
        )
    }
}

fn word(buf: &[u64], page: usize, k: usize) -> u32 {
    (u64::from_le(buf[page * 512 + k / 2]) >> (32 * (k % 2))) as u32
}

// Decode the actual staged bytecode independently of the closed forms. The
// register values and operands are local. Never dereference a GPU pointer.
fn interpret(buf: &[u64], x: u32, index: u32, size: usize) -> u32 {
    let mut regs = [x, index, 0, 0, 0, 0, 0, 0];
    for pc in 0..size {
        let [op, dst, a, b] = word(buf, 14, pc * 2).to_le_bytes();
        let imm = word(buf, 14, pc * 2 + 1);
        assert!(dst < 8 && a < 8 && b < 8);
        assert_eq!(op == 0, pc + 1 == size);
        if op != 1 {
            assert_eq!(imm, 0);
        }
        let left = regs[a as usize];
        let right = regs[b as usize];
        regs[dst as usize] = match op {
            0 => return left,
            1 => imm,
            2 => left.wrapping_add(right),
            3 => left.wrapping_sub(right),
            4 => left.wrapping_mul(right),
            5 => left ^ right,
            10 => left.rotate_right(right),
            _ => panic!("unexpected instruction {op}"),
        };
    }
    panic!("missing return")
}

fn execute(buf: &mut [u64], program: u32) {
    let n = [1, 8, 256][program as usize];
    let tag = 0x9c31_0086 + program;
    assert_eq!(word(buf, 11, 92), 129);
    assert_eq!(word(buf, 11, 93), 0xffff_fffe);
    assert_eq!(u64::from_le(buf[11 * 512 + 47]), 0x80_4021_2000);
    assert_eq!(word(buf, 12, 12), 2);
    assert_eq!(word(buf, 12, 20), 0x0002_1701);
    assert_eq!(word(buf, 12, 26), tag);
    assert_eq!(buf[7 * 512], 0);
    assert_eq!(buf[4 * 512 + 17], 0);
    assert_eq!(buf[4 * 512 + 19], 0);
    assert_eq!(
        mmu::decode_pte(u64::from_le(buf[4 * 512 + 18])),
        Some((DMA + 14 * 4096, Sys, Access::ReadOnly, false))
    );
    for i in 0..1024 {
        let x = (i as u64 * 0x94d0_49bb) as u32 ^ 0x81ff_23ab;
        assert_eq!(word(buf, 8, i), x);
        if i < 129 {
            let y = interpret(buf, x, 0xffff_fffeu32.wrapping_add(i as u32), n);
            assert_eq!(word(buf, 9, i), !y);
            buf[9 * 512 + i / 2] ^= (u64::from(u32::MAX) << (32 * (i % 2))).to_le();
            assert_eq!(word(buf, 9, i), y);
        } else {
            assert_eq!(word(buf, 9, i), x ^ tag);
        }
    }
    buf[7 * 512] = u64::from(tag).to_le();
}

#[test]
fn three_staged_programs_require_both_results_and_release() {
    let mut buf = vec![u64::MAX; 15 * 512];
    for program in [2, 1, 0] {
        assert_eq!(call(&mut buf, 1, program), 0);
        let fresh = buf.clone();
        assert_eq!(call(&mut buf, 0, program), 0);
        assert_eq!(call(&mut buf, 2, program), MISMATCH);
        assert_eq!(call(&mut buf, 3, program), 7 * 4096);
        assert_eq!(buf, fresh);
        execute(&mut buf, program);
        let done = buf.clone();
        assert_eq!(call(&mut buf, 0, program), MISMATCH);
        assert_eq!(call(&mut buf, 2, program), 0);
        assert_eq!(call(&mut buf, 3, program), -1);
        assert_eq!(call(&mut buf, 2, (program + 1) % 3), MISMATCH);
        assert_eq!(buf, done);
        buf[7 * 512] = 0;
        assert_eq!(call(&mut buf, 2, program), MISMATCH);
        buf.copy_from_slice(&fresh);
        buf[7 * 512] = done[7 * 512];
        assert_eq!(call(&mut buf, 2, program), MISMATCH);
        assert_eq!(call(&mut buf, 3, program), 9 * 4096);
    }
}

#[test]
fn bytecode_guards_permissions_and_metadata_are_bound_to_selection() {
    let mut buf = vec![0; 15 * 512];
    assert_eq!(call(&mut buf, 1, 2), 0);
    execute(&mut buf, 2);
    // SAFETY: this test owns a complete, aligned, initialized image.
    let crc = unsafe { gcl_gr_digest(buf.as_ptr().cast(), 15 * 4096, 0) };
    assert_eq!(crc, 0xb0b8_6072);
    let at = |page, offset| page * 4096usize + offset;
    let targeted = [
        at(4, 17 * 8),
        at(4, 18 * 8),
        at(4, 18 * 8 + 1),
        at(4, 19 * 8),
        at(7, 4),
        at(9, 129 * 4),
        at(10, 2047),
        at(10, 2048),
        at(11, 0x178),
        at(11, 0x17c),
        at(11, 0x118),
        at(12, 81),
        at(12, 193),
        at(13, 4095),
        at(14, 255 * 8),
        at(14, 2048),
    ];
    let boundaries = (0..15).flat_map(|page| [at(page, 0), at(page, 4095)]);
    let operations = (0..512).map(|dword| at(14, 4 * dword));
    for offset in boundaries.chain(targeted).chain(operations) {
        let bit = (0x40u64 << (8 * (offset % 8))).to_le();
        buf[offset / 8] ^= bit;
        let bad = buf.clone();
        assert_eq!(call(&mut buf, 2, 2), MISMATCH);
        assert_eq!(call(&mut buf, 3, 2), offset as i32);
        assert_eq!(buf, bad);
        buf[offset / 8] ^= bit;
    }
    for source in [1, 5, 7, 9, 11, 12, 14, 16] {
        let mut bad = buf.clone();
        bad[4 * 512 + 18] = bad[4 * 512 + source];
        assert_eq!(call(&mut bad, 2, 2), MISMATCH);
    }
    // A valid but different bytecode page must not satisfy the tag or
    // checksum for the selected program.
    let mut other = buf.clone();
    assert_eq!(call(&mut other, 1, 1), 0);
    buf[14 * 512..].copy_from_slice(&other[14 * 512..]);
    assert_eq!(call(&mut buf, 2, 2), MISMATCH);
}

#[test]
fn reject_invalid_program_extents_before_touching_the_image() {
    let mut buf = vec![0x5555_5555_5555_5555u64; 15 * 512];
    let prev = buf.clone();
    let len = buf.len() * 8;
    let p: *mut u8 = buf.as_mut_ptr().cast();
    for (size, dma, mask, mode, program, context) in [
        (len - 4096, DMA, MASK, 1, 0, CONTEXT),
        (len, DMA, MASK, 4, 1, CONTEXT),
        (len, DMA, MASK, 1, 3, CONTEXT),
        (len, DMA, MASK, 1, u32::MAX, CONTEXT),
        (len, DMA + 1, MASK, 1, 0, CONTEXT),
        (len, 0, MASK, 1, 0, CONTEXT),
        (len, DMA, MASK - 1, 1, 0, CONTEXT),
        (len, DMA, MASK, 1, 0, 0),
        (len, DMA, MASK, 1, 0, DMA + 14 * 4096),
        (len, DMA, MASK, 1, 0, CONTEXT + 1),
        (len, DMA, MASK, 1, 0, MASK + 1),
        (len, MASK + 1 - PAGE, MASK, 1, 0, CONTEXT),
    ] {
        // SAFETY: private initialized memory and simulated invalid IOVAs.
        let rc = unsafe { gcl_gr_program(p, size, dma, mask, mode, program, context) };
        assert_eq!(rc, INVALID);
        assert_eq!(buf, prev);
    }
}

fn client_code() -> Vec<u8> {
    let code = [
        0x5bad_f00d_0000_0201u64,
        0x02000305,
        0x01030408,
        0x01030509,
        0x0200060b,
        0x0504060c,
        0x60000,
    ];
    code.into_iter().flat_map(u64::to_le_bytes).collect()
}

#[test]
fn client_ffi_checks_reference_aliases_and_release() {
    let code = client_code();
    let mut m = vec![0u64; 15 * 512];
    let mut crc = 0;
    let ptr = m.as_mut_ptr().cast::<u8>();
    let call = |mode, op, len| unsafe {
        gcl_client_image(ptr, PROGRAM_LEN, DMA, MASK, mode, op, len, CONTEXT)
    };
    // SAFETY: private disjoint buffers except for the rejected alias probe.
    unsafe {
        for n in [0, 1, 8, 55] {
            assert_eq!(gcl_client_reference(code.as_ptr(), n, &mut crc), INVALID);
            assert_eq!(call(1, code.as_ptr(), n), INVALID);
        }
        assert_eq!(crc, 0);
        assert_eq!(gcl_client_reference(code.as_ptr(), code.len(), &mut crc), 0);
    }
    assert_eq!(crc, 0x72ea_def3);
    assert_eq!(call(1, ptr, 8), INVALID);
    assert_eq!(call(1, code.as_ptr(), code.len()), 0);
    assert_eq!(call(0, code.as_ptr(), code.len()), 0);
    assert_eq!(call(2, code.as_ptr(), code.len()), MISMATCH);
    for v in &mut m[9 * 512..9 * 512 + 64] {
        *v = !*v;
    }
    m[9 * 512 + 64] ^= u64::from(u32::MAX).to_le();
    m[7 * 512] = u64::from(CLIENT_TAG).to_le();
    assert_eq!(call(2, code.as_ptr(), code.len()), 0);
    assert_eq!(unsafe { gcl_gr_digest(ptr, PROGRAM_LEN, 0) }, crc);
    m[7 * 512] = u64::from(CLIENT_TAG - 1).to_le();
    assert_eq!(call(2, code.as_ptr(), code.len()), MISMATCH);
}

fn series(buf: &mut [u64], mode: u32, code: &[u8], seq: u32) -> i32 {
    // SAFETY: disjoint, aligned host image, no DMA, private snapshot.
    unsafe {
        gcl_series_image(
            buf.as_mut_ptr().cast(),
            size_of_val(buf),
            DMA,
            MASK,
            mode,
            code.as_ptr(),
            code.len(),
            CONTEXT,
            seq,
        )
    }
}

fn local(buf: &mut [u64], mode: u32, code: &[u8], seq: u32, vram: u64) -> i32 {
    // SAFETY: simulated addresses, disjoint host buffers and no device IO.
    unsafe {
        gcl_series_vram(
            buf.as_mut_ptr().cast(),
            size_of_val(buf),
            DMA,
            MASK,
            mode,
            code.as_ptr(),
            code.len(),
            CONTEXT,
            seq,
            vram,
        )
    }
}

#[test]
fn series_switches_programs_across_wrap_and_chains_all_dst_pages() {
    check_series(series);
}

#[test]
fn vram_series_keeps_the_same_mapping_across_wrap() {
    check_series(|buf, mode, code, seq| local(buf, mode, code, seq, 0x1_abcd_0000));
}

fn series_programs() -> [Vec<u8>; 3] {
    let mut full = [2, 0, 0, 1, 0, 0, 0, 0].repeat(255);
    full.extend_from_slice(&[0; 8]);
    [client_code(), vec![0; 8], full]
}

fn series_output(seq: u32, x: u32, i: usize) -> u32 {
    let index = (i as u32).wrapping_sub(2);
    let key = 0x5bad_f00d;
    match seq % 3 {
        0 if x < key => (x ^ key).wrapping_shl(index),
        0 => (x ^ key).wrapping_shr(index),
        1 => x,
        _ => x.wrapping_add(index.wrapping_mul(255)),
    }
}

fn check_series(series: impl Fn(&mut [u64], u32, &[u8], u32) -> i32) {
    let programs = series_programs();
    let mut buf = vec![u64::MAX; 15 * 512];
    let mut previous = 0;
    for seq in 0..519u32 {
        let code = &programs[seq as usize % 3];
        let tag = TAG + seq;
        let old = buf.clone();
        let mode = if seq == 0 { 1 } else { 4 };
        assert_eq!(series(&mut buf, mode, code, seq), 0);
        assert_eq!(series(&mut buf, 0, code, seq), 0);
        assert_eq!(word(&buf, 12, 26), tag);
        assert_eq!(word(&buf, 7, 0), 0);
        if seq > 0 {
            for page in [0, 1, 2, 3, 4, 6, 8, 10, 11, 13] {
                let range = page * 512..(page + 1) * 512;
                assert_eq!(buf[range.clone()], old[range]);
            }
        }
        for i in 0..512 {
            let entry = if i <= seq as usize {
                0x0000_3080_4020_3000
            } else {
                0
            };
            assert_eq!(u64::from_le(buf[5 * 512 + i]), entry);
        }
        // Compute directly from the three client formulas, not the VM.
        for i in 0..1024 {
            let x = (i as u32).wrapping_mul(0x94d0_49bb) ^ 0x81ff_23ab;
            assert_eq!(word(&buf, 8, i), x);
            if i >= 129 {
                assert_eq!(word(&buf, 9, i), x ^ tag);
                continue;
            }
            let y = series_output(seq, x, i);
            assert_eq!(word(&buf, 9, i), !y);
            buf[9 * 512 + i / 2] ^= (u64::from(u32::MAX) << (32 * (i % 2))).to_le();
        }
        buf[7 * 512] = u64::from(tag).to_le();
        assert_eq!(series(&mut buf, 2, code, seq), 0);
        let mut expected = 0;
        // SAFETY: the CPU owns all buffers and the completed image.
        unsafe {
            assert_eq!(
                gcl_series_reference(code.as_ptr(), code.len(), seq, previous, &mut expected),
                0
            );
            previous = gcl_gr_digest(buf.as_ptr().cast(), PROGRAM_LEN, previous);
        }
        assert_eq!(previous, expected);
        if seq == 511 || seq == 512 {
            assert_eq!(series(&mut buf, 3, code, seq), -1);
            assert_eq!(series(&mut buf, 2, code, seq - 1), MISMATCH);
        }
    }
    // Independent zlib.crc32 across all 519 pages (lab/test-live-log.py).
    assert_eq!(previous, 0x2221_315e);
}

const LOCAL_A: u64 = 0x1_abcd_0000;

fn chain(buf: &mut [u64], mode: u32, code: &[u8], seq: u32, expected: *const u32) -> i32 {
    // SAFETY: CPU test buffers, private oracle or an explicitly rejected pointer.
    unsafe {
        gcl_series_chain(
            buf.as_mut_ptr().cast(),
            size_of_val(buf),
            DMA,
            MASK,
            mode,
            code.as_ptr(),
            code.len(),
            CONTEXT,
            seq,
            LOCAL_A,
            expected,
            0,
            0,
        )
    }
}

#[test]
fn chain_swaps_cb_addresses_retains_mirrors_and_checks_both_local_pages() {
    let programs = series_programs();
    let mut oracle = [0xface_feed; 2048];
    for seq in 0..519 {
        let code = &programs[seq as usize % 3];
        // SAFETY: private contiguous pages initialized once, advanced in order.
        assert_eq!(
            unsafe { gcl_chain_reference(oracle.as_mut_ptr(), code.as_ptr(), code.len(), seq) },
            0
        );
    }
    let expected = oracle.as_ptr();
    let none = core::ptr::null();
    let mut buf = vec![0; 15 * 512];
    assert_eq!(chain(&mut buf, 1, &programs[0], 0, none), 0);
    for (slot, pa) in [(7, LOCAL_A), (9, LOCAL_A + PAGE)] {
        assert_eq!(
            mmu::decode_pte(u64::from_le(buf[4 * 512 + slot])),
            Some((pa, mmu::Aperture::Vram, Access::ReadWrite, false))
        );
    }
    let initial = buf.clone();
    let mut pages = [[0u32; 1024]; 2];
    for (k, page) in pages.iter_mut().enumerate() {
        for (i, x) in page.iter_mut().enumerate() {
            *x = word(&buf, 8 + k, i);
        }
    }
    for seq in 0..519 {
        let code = &programs[seq as usize % 3];
        if seq > 0 {
            assert_eq!(chain(&mut buf, 4, code, seq, none), 0);
        }
        assert_eq!(chain(&mut buf, 0, code, seq, none), 0);
        assert_eq!(buf[..5 * 512], initial[..5 * 512]);
        assert_eq!(buf[8 * 512..10 * 512], initial[8 * 512..10 * 512]);
        let src = seq as usize & 1;
        let dst = src ^ 1;
        let va = [0x80_4020_7000, 0x80_4020_9000];
        assert_eq!(u64::from_le(buf[11 * 512 + 44]), va[src]);
        assert_eq!(u64::from_le(buf[11 * 512 + 45]), va[dst]);
        assert_eq!(word(&buf, 12, 26), TAG + seq);
        for i in 0..129 {
            pages[dst][i] = series_output(seq, pages[src][i], i);
        }
        buf[7 * 512] = u64::from(TAG + seq).to_le();
        if seq < 518 {
            assert_eq!(chain(&mut buf, 2, code, seq, none), 0);
        }
    }
    let code = &programs[2];
    assert_eq!(pages.as_flattened(), &oracle);
    assert_eq!(crc32(&pages[0]), 0x549f_de87);
    assert_eq!(crc32(&pages[1]), 0xde76_89c5);
    assert_eq!(chain(&mut buf, 2, code, 518, none), INVALID);
    let alias = buf.as_ptr().wrapping_add(8 * 512).cast();
    assert_eq!(chain(&mut buf, 2, code, 518, alias), INVALID);
    assert_eq!(chain(&mut buf, 2, code, 518, expected), MISMATCH);
    for (k, page) in pages.iter().enumerate() {
        for (i, &[lo, hi]) in page.as_chunks::<2>().0.iter().enumerate() {
            buf[(8 + k) * 512 + i] = (u64::from(lo) | (u64::from(hi) << 32)).to_le();
        }
        if k == 0 {
            assert_eq!(chain(&mut buf, 2, code, 518, expected), MISMATCH);
        }
    }
    assert_eq!(chain(&mut buf, 2, code, 518, expected), 0);
    assert_eq!(chain(&mut buf, 3, code, 518, expected), -1);
    for slot in [8 * 512, 9 * 512 - 1, 9 * 512, 10 * 512 - 1] {
        buf[slot] ^= (1u64 << 56).to_le();
        assert_eq!(chain(&mut buf, 2, code, 518, expected), MISMATCH);
        assert_eq!(
            chain(&mut buf, 3, code, 518, expected),
            (slot * 8 + 7) as i32
        );
        buf[slot] ^= (1u64 << 56).to_le();
    }
}

#[test]
fn resident_programs_preserve_guards_and_rotate_read_only_pages() {
    let mut buf = vec![0u64; 15 * 512];
    let programs = series_programs();
    let pa = LOCAL_A + 2 * PAGE;
    let invoke = |buf: &mut [u64], mode, seq: u32, base, count| {
        let code = &programs[seq as usize % 3];
        // SAFETY: private CPU image and independent test code, no device access.
        unsafe {
            gcl_series_chain(
                buf.as_mut_ptr().cast(),
                size_of_val(buf),
                DMA,
                MASK,
                mode,
                code.as_ptr(),
                code.len(),
                CONTEXT,
                seq,
                LOCAL_A,
                core::ptr::null(),
                base,
                count,
            )
        }
    };
    for (base, count) in [
        (pa, 0),
        (pa, 1),
        (pa, 9),
        (pa + 1, 3),
        (LOCAL_A, 2),
        (LOCAL_A - PAGE, 3),
        ((1 << 37) - 2 * PAGE, 3),
    ] {
        assert_eq!(invoke(&mut buf, 1, 0, base, count), INVALID);
    }
    assert_eq!(invoke(&mut buf, 1, 0, pa, 3), 0);
    buf[14 * 512] = 123; // Unmapped scratch is independent from the programs.
    for seq in 0..519 {
        if seq > 0 {
            assert_eq!(invoke(&mut buf, 4, seq, pa, 3), 0);
        }
        let i = (seq % 3) as usize;
        let slot = 4 * 512 + 18 + 2 * i;
        assert_eq!(
            u64::from_le(buf[slot]),
            ((pa + i as u64 * PAGE) >> 4) | 0x0600_0000_0000_00c9
        );
        assert_eq!(buf[slot + 1], 0);
        assert_eq!(u64::from_le(buf[11 * 512 + 47]), OPS + 2 * PAGE * i as u64);
        assert_eq!(buf[14 * 512], 123);
        buf[slot] ^= 0x40;
        assert_eq!(invoke(&mut buf, 0, seq, pa, 3), MISMATCH);
        buf[slot] ^= 0x40;
        buf[7 * 512] = u64::from(TAG + seq).to_le();
        if seq != 518 {
            assert_eq!(invoke(&mut buf, 2, seq, pa, 3), 0);
        }
    }
}

#[test]
fn chain_rejects_bad_reference_and_control_state() {
    let mut oracle = [0xaaaa_aaaau32; 2048];
    let p = oracle.as_mut_ptr();
    let code = [0; 8];
    // SAFETY: all pointers are backed by valid storage; invalid ranges are rejected.
    unsafe {
        assert_eq!(gcl_chain_reference(p, code.as_ptr(), 8, 4096), INVALID);
        assert_eq!(gcl_chain_reference(p, code.as_ptr(), 7, 0), INVALID);
        assert_eq!(gcl_chain_reference(p, p.cast(), 8, 0), INVALID);
        assert_eq!(
            gcl_chain_reference(core::ptr::null_mut(), code.as_ptr(), 8, 0),
            INVALID
        );
    }
    assert!(oracle.iter().all(|&x| x == 0xaaaa_aaaa));
    let mut buf = vec![0; 15 * 512];
    let none = core::ptr::null();
    assert_eq!(chain(&mut buf, 1, &code, 0, none), 0);
    assert_eq!(local(&mut buf, 0, &code, 0, LOCAL_A), MISMATCH);
    assert_eq!(chain(&mut buf, 4, &code, 1, none), MISMATCH);
    buf[7 * 512] = u64::from(TAG).to_le();
    assert_eq!(chain(&mut buf, 2, &code, 0, none), 0);
    assert_eq!(chain(&mut buf, 4, &code, 1, none), 0);
    buf[7 * 512] = u64::from(TAG + 1).to_le();
    for slot in [
        4 * 512 + 7,
        4 * 512 + 9,
        5 * 512 + 1,
        7 * 512,
        8 * 512,
        10 * 512 - 1,
        10 * 512,
        11 * 512 + 44,
        11 * 512 + 45,
        12 * 512 + 13,
        13 * 512,
        14 * 512,
    ] {
        buf[slot] ^= 1;
        let changed = buf.clone();
        assert_eq!(chain(&mut buf, 2, &code, 1, none), MISMATCH);
        if slot != 14 * 512 {
            assert_eq!(chain(&mut buf, 4, &code, 2, none), MISMATCH);
        }
        assert_eq!(buf, changed);
        buf[slot] ^= 1;
    }
}

#[test]
fn vram_changes_only_two_leaves_and_requires_complete_readback() {
    const SRC: usize = 4 * 512 + 7;
    const DST: usize = 4 * 512 + 9;
    let code = [0; 8];
    let mut sys = vec![0; 15 * 512];
    assert_eq!(series(&mut sys, 1, &code, 0), 0);
    let mut buf = vec![u64::MAX; 15 * 512];
    for pa in [1 << 20, (1 << 37) - 2 * PAGE] {
        assert_eq!(local(&mut buf, 1, &code, 0, pa), 0);
        assert_eq!(series(&mut buf, 0, &code, 0), MISMATCH);
        assert_eq!(local(&mut sys, 0, &code, 0, pa), MISMATCH);
        let mut expected = sys.clone();
        for (slot, addr, access) in [
            (SRC, pa, Access::ReadOnly),
            (DST, pa + PAGE, Access::ReadWrite),
        ] {
            assert_eq!(
                mmu::decode_pte(u64::from_le(buf[slot])),
                Some((addr, mmu::Aperture::Vram, access, false))
            );
            expected[slot] = buf[slot];
        }
        assert_eq!(buf, expected);
        // A release alone cannot make the untouched destination mirror valid.
        let mut device = buf.clone();
        execute(&mut device, 0);
        buf[7 * 512] = device[7 * 512];
        assert_eq!(local(&mut buf, 2, &code, 0, pa), MISMATCH);
        buf[8 * 512..10 * 512].copy_from_slice(&device[8 * 512..10 * 512]);
        assert_eq!(local(&mut buf, 2, &code, 0, pa), 0);
        for (slot, diff) in [
            (SRC, 4u64),
            (SRC, 0x40),
            (DST, 8),
            (DST, 0x40),
            (DST, 0x100),
            (8 * 512, 1),
            (10 * 512 - 1, 1),
        ] {
            buf[slot] ^= diff.to_le();
            assert_eq!(local(&mut buf, 2, &code, 0, pa), MISMATCH);
            assert_eq!(
                local(&mut buf, 3, &code, 0, pa),
                (slot * 8) as i32 + (diff.trailing_zeros() / 8) as i32
            );
            buf[slot] ^= diff.to_le();
        }
        let changed = if pa == 1 << 20 { pa + PAGE } else { pa - PAGE };
        assert_eq!(local(&mut buf, 4, &code, 1, changed), MISMATCH);
        assert_eq!(series(&mut buf, 4, &code, 1), MISMATCH);
        assert_eq!(buf, device);
    }
    let done = buf.clone();
    for pa in [
        0,
        (1 << 20) - PAGE,
        (1 << 20) + 1,
        (1 << 37) - PAGE,
        1 << 37,
        u64::MAX,
    ] {
        assert_eq!(local(&mut buf, 1, &code, 0, pa), INVALID);
    }
    assert_eq!(local(&mut buf, 4, &code, u32::MAX, 1 << 20), INVALID);
    assert_eq!(buf, done);
}

#[test]
fn series_rejects_bad_transitions_and_aliases_without_writes() {
    let code = [0; 8];
    let mut buf = vec![0; 15 * 512];
    assert_eq!(series(&mut buf, 1, &code, 0), 0);
    let before = buf.clone();
    for (mode, seq) in [(1, 1), (4, 0), (5, 1), (4, 519), (2, u32::MAX)] {
        assert_eq!(series(&mut buf, mode, &code, seq), INVALID);
    }
    assert_eq!(series(&mut buf, 4, &code, 1), MISMATCH);
    assert_eq!(buf, before);
    execute(&mut buf, 0);
    assert_eq!(series(&mut buf, 2, &code, 0), 0);
    let done = buf.clone();
    assert_eq!(series(&mut buf, 4, &code, 2), MISMATCH);
    assert_eq!(series(&mut buf, 4, &[0; 16], 1), INVALID);
    let mut digest = 0xfeed_abcd;
    let ptr = buf.as_mut_ptr().cast::<u8>();
    // SAFETY: all probes are in bounds, aliases must fail before use.
    unsafe {
        assert_eq!(
            gcl_series_reference(code.as_ptr(), 8, 519, 0, &mut digest),
            INVALID
        );
        assert_eq!(gcl_series_reference(ptr, 8, 1, 0, ptr.cast()), INVALID);
        assert_eq!(
            gcl_series_image(
                ptr,
                PROGRAM_LEN,
                DMA,
                MASK,
                4,
                ptr.add(14 * 4096),
                8,
                CONTEXT,
                1
            ),
            INVALID
        );
    }
    assert_eq!(digest, 0xfeed_abcd);
    assert_eq!(buf, done);
    for slot in [
        0,
        5 * 512,
        5 * 512 + 1,
        6 * 512,
        7 * 512,
        8 * 512,
        10 * 512,
        11 * 512 + 47,
        12 * 512 + 13,
        13 * 512,
    ] {
        buf[slot] ^= 1;
        let bad = buf.clone();
        assert_eq!(series(&mut buf, 4, &code, 1), MISMATCH);
        assert_eq!(buf, bad);
        buf[slot] ^= 1;
    }
}
