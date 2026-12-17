// SPDX-License-Identifier: GPL-2.0-only
//! CPU-only candidate layout. No channel creation, CUDA, or hardware submission.
//! rustc --edition 2024 --test -D warnings lab/gr-program-plan.rs -o /tmp/gr-plan
#[path = "../kernel/gpfifo.rs"]
mod gpfifo;
#[path = "../kernel/gr_stage.rs"]
mod gr_stage;
#[allow(dead_code)]
#[path = "../src/native_queue.rs"]
mod native_queue;
#[path = "../kernel/nv_mmu.rs"]
mod nv_mmu;

use native_queue::{BinaryOp, Instruction, Instruction::*};
use nv_mmu::{Access::ReadOnly, Aperture::Sys};

// app_program.rs also defines App::unload. Supply just the field shapes it
// needs to type-check, without constructing a queue or emulating the driver.
type Result<T> = std::result::Result<T, i32>;
const INVALID: i32 = -22;
const EPROTO: i32 = -71;
const EOVERFLOW: i32 = -75;
const ENOSPC: i32 = -28;
const STALE: i32 = -116;
const BUSY: i32 = -16;
#[derive(PartialEq)]
enum Kind {
    Program(u64),
}
struct Buffer {
    kind: Kind,
}
#[allow(dead_code)]
enum Job {
    Buffer(Buffer),
}
struct Memory<'a> {
    programs: program::Store<'a>,
}
struct App<'a> {
    jobs: &'a [Option<Job>],
    mem: Memory<'a>,
}
#[allow(dead_code)]
#[path = "../kernel/app_program.rs"]
mod program;

const PAGE: usize = 4096;
const DMA: u64 = 0x3000_0000;
const VA: u64 = 0x80_4020_0000;
const OPS: u64 = VA + 18 * 4096; // QMD at 16, guards at 17 and 19
const PTE: usize = 4 * PAGE + 18 * 8;
const TEXT: &[u8; 2048] = include_bytes!("../kernel/interpreter.sm86");
const N: u32 = 129;
const BASE: u32 = 0xffff_fffe;
const TAG: u32 = 0x9c31_0086;

fn pristine() -> Vec<u8> {
    let mut image = vec![0u64; 14 * PAGE / 8];
    for mode in [1, 0] {
        // SAFETY: private aligned host storage, simulated disjoint DMA ranges.
        let rc = unsafe {
            gr_stage::gcl_gr_stage(
                image.as_mut_ptr().cast(),
                14 * PAGE,
                DMA,
                (1 << 47) - 1,
                mode,
                N,
                BASE,
                TAG,
                0x4000_0000,
            )
        };
        assert_eq!(rc, 0);
    }
    let mut bytes: Vec<u8> = image.into_iter().flat_map(u64::to_ne_bytes).collect();
    bytes.resize(15 * PAGE, 0);
    bytes
}

fn encode_program(m: &mut [u8]) {
    // Same typed fields as kernel/app_compute.rs::Image::build.
    m[11 * PAGE + 0x178..11 * PAGE + 0x180].copy_from_slice(&OPS.to_le_bytes());
    m[12 * PAGE + 20 * 4 + 1] = program::REGISTERS as u8;
}

struct Plan {
    image: Vec<u8>,
    instructions: usize,
}

impl Plan {
    fn stage(upload: &[u8]) -> Option<Self> {
        // SAFETY: Entry contains only integers and bytes. Match the zeroed
        // Scratch allocation the production Store constructor expects.
        let mut entries: [program::Entry; 1] = unsafe { std::mem::zeroed() };
        let mut store = program::Store::new(&mut entries);
        let id = store.load(1, upload).ok()?;
        let upload = store.get(id).ok()?;
        let mut m = pristine();
        let pte = nv_mmu::pte(DMA + 14 * 4096, Sys, ReadOnly, false)?;
        m[PTE..PTE + 8].copy_from_slice(&pte.to_le_bytes());
        m[10 * PAGE..10 * PAGE + TEXT.len()].copy_from_slice(TEXT);
        m[14 * PAGE..14 * PAGE + upload.len()].copy_from_slice(upload);
        encode_program(&mut m);
        for i in 0..N as usize {
            let x = word(&m, 8 * PAGE + 4 * i);
            let expected = program::run(upload, x, BASE.wrapping_add(i as u32)).ok()?;
            let at = 9 * PAGE + 4 * i;
            m[at..at + 4].copy_from_slice(&(!expected).to_le_bytes());
        }
        Some(Self {
            image: m,
            instructions: upload.len() / 8,
        })
    }

    // The PTX has a hard budget and terminates on RETURN. Bind the exact
    // length to independent host metadata, never infer it from zero padding.
    fn checked<'a>(&'a self, original: &[u8]) -> Option<&'a [u8]> {
        let m = &self.image;
        if m.len() != 15 * PAGE || self.instructions.checked_mul(8)? != original.len() {
            return None;
        }
        program::verify(original).ok()?;
        let code = &m[14 * PAGE..14 * PAGE + original.len()];
        let pointer = qword(m, 11 * PAGE + 0x178);
        if code != original
            || pointer != OPS
            || nv_mmu::path(pointer)?[4] != 18
            || nv_mmu::decode_pte(qword(m, PTE))? != (DMA + 14 * 4096, Sys, ReadOnly, false)
            || word(m, 12 * PAGE + 80) != 0x0002_1701
            || &m[10 * PAGE..10 * PAGE + 2048] != TEXT
        {
            return None;
        }
        // Compare everything else, including both guards, all other mappings,
        // the prefetch page, the code tails and the unused destination words.
        let mut expected = pristine();
        for (off, bytes) in [
            (PTE, 8),
            (10 * PAGE, 2048),
            (11 * PAGE + 0x178, 8),
            (12 * PAGE + 80, 4),
            (14 * PAGE, original.len()),
        ] {
            expected[off..off + bytes].copy_from_slice(&m[off..off + bytes]);
        }
        for i in 0..N as usize {
            let x = word(&expected, 8 * PAGE + i * 4);
            let y = program::run(original, x, BASE.wrapping_add(i as u32)).ok()?;
            let at = 9 * PAGE + i * 4;
            expected[at..at + 4].copy_from_slice(&(!y).to_le_bytes());
        }
        (m == &expected).then_some(code)
    }
}

fn word(m: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(m[at..at + 4].try_into().unwrap())
}
fn qword(m: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(m[at..at + 8].try_into().unwrap())
}
fn encode(ops: &[Instruction]) -> Vec<u8> {
    ops.iter().flat_map(|op| op.encode().unwrap()).collect()
}

#[test]
fn guarded_interpreter_matches_client_arithmetic() {
    use BinaryOp::*;
    let mul = [
        Imm(2, 0x9e37_79b1),
        Binary(Mul, 3, 0, 2),
        Binary(Add, 3, 3, 1),
        Imm(4, 0x1357_9bdf),
        Binary(Sub, 3, 3, 4),
        Binary(Rotr, 5, 3, 1),
        Binary(Xor, 5, 5, 0),
        Return(5),
    ];
    let mut full = vec![Binary(Add, 0, 0, 1); 255];
    full.push(Return(0));
    for upload in [encode(&mul), encode(&full), encode(&[Return(0)])] {
        let plan = Plan::stage(&upload).unwrap();
        let code = plan.checked(&upload).unwrap();
        for i in 0..N {
            let x = word(&plan.image, 8 * PAGE + 4 * i as usize);
            let index = BASE.wrapping_add(i);
            let expected = match code.len() {
                64 => {
                    x.wrapping_mul(0x9e37_79b1)
                        .wrapping_add(index)
                        .wrapping_sub(0x1357_9bdf)
                        .rotate_right(index)
                        ^ x
                }
                2048 => x.wrapping_add(index.wrapping_mul(255)),
                8 => x,
                _ => unreachable!(),
            };
            assert_eq!(program::run(code, x, index), Ok(expected));
            assert_eq!(word(&plan.image, 9 * PAGE + 4 * i as usize), !expected);
        }
    }
}

#[test]
fn reject_alias_permission_length_code_and_padding_mutations() {
    let upload = encode(&[Imm(2, 42), Return(2)]);
    let mut plan = Plan::stage(&upload).unwrap();
    for (at, bit) in [
        (PTE, 0x40),
        (PTE + 1, 1),
        (PTE - 8, 1),
        (PTE + 8, 1),
        (4 * PAGE + 11 * 8, 0x40),
        (4 * PAGE + 11 * 8 + 1, 1),
        (10 * PAGE, 1),
        (10 * PAGE + 2048, 1),
        (11 * PAGE + 0x179, 0x20),
        (11 * PAGE + 0x17c, 1),
        (11 * PAGE + 0x170, 1),
        (12 * PAGE + 81, 1),
        (12 * PAGE + 193, 0x10),
        (13 * PAGE, 1),
        (14 * PAGE + 4, 1),
        (14 * PAGE + 8, 1),
        (14 * PAGE + 16, 1),
        (15 * PAGE - 1, 1),
    ] {
        plan.image[at] ^= bit;
        assert!(plan.checked(&upload).is_none(), "offset {at}");
        plan.image[at] ^= bit;
    }
    for bad in [0, 1, 3, 256, usize::MAX] {
        plan.instructions = bad;
        assert!(plan.checked(&upload).is_none());
    }
    plan.instructions = 2;
    assert!(plan.checked(&upload).is_some());
    plan.image.pop();
    assert!(plan.checked(&upload).is_none());
    for bad in [
        &upload[..0],
        &upload[..8],
        &upload[..15],
        &[0; 16],
        &[0; 2056],
    ] {
        assert!(Plan::stage(bad).is_none());
    }
}
