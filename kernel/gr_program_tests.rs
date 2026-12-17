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

#[test]
fn client_ffi_checks_reference_aliases_and_release() {
    let code = [
        0x5bad_f00d_0000_0201u64,
        0x02000305,
        0x01030408,
        0x01030509,
        0x0200060b,
        0x0504060c,
        0x60000,
    ];
    let code: Vec<u8> = code.into_iter().flat_map(u64::to_le_bytes).collect();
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
