// SPDX-License-Identifier: GPL-2.0-only
//! CPU-only Store tests for three fixed GR profiles and a client-defined
//! program. No channel creation, CUDA, or hardware submission.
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
const CONTEXT: u64 = 0x4000_0000;

fn pristine(tag: u32) -> Vec<u8> {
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
                tag,
                CONTEXT,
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
    tag: u32,
}

impl Plan {
    fn stage(upload: &[u8], tag: u32) -> Option<Self> {
        // SAFETY: Entry contains only integers and bytes. Match the zeroed
        // Scratch allocation the production Store constructor expects.
        let mut entries: [program::Entry; 1] = unsafe { std::mem::zeroed() };
        let mut store = program::Store::new(&mut entries);
        let id = store.load(1, upload).ok()?;
        Self::from_store(&store, id, tag)
    }

    fn from_store(store: &program::Store<'_>, id: u64, tag: u32) -> Option<Self> {
        let upload = store.get(id).ok()?;
        let mut m = pristine(tag);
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
            tag,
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
        let mut expected = pristine(self.tag);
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

    // The client-side upload has passed Store verification. Match the entire
    // native image again before emulating stores, then signal completion last.
    fn complete(&self, original: &[u8], native: &mut [u64]) -> Option<()> {
        let code = self.checked(original)?;
        let bytes = image_bytes(native);
        if bytes != self.image {
            return None;
        }
        for i in 0..N as usize {
            let x = word(bytes, 8 * PAGE + 4 * i);
            let y = program::run(code, x, BASE.wrapping_add(i as u32)).ok()?;
            let at = 9 * PAGE + 4 * i;
            bytes[at..at + 4].copy_from_slice(&y.to_le_bytes());
        }
        bytes[7 * PAGE..7 * PAGE + 4].copy_from_slice(&self.tag.to_le_bytes());
        Some(())
    }
}

// Use the public C ABI from the same binary without exposing private kernel
// modules to the lab. Only the fixture index is passed, never client bytecode.
unsafe extern "C" {
    fn gcl_gr_program(
        cpu: *mut u8,
        len: usize,
        dma: u64,
        mask: u64,
        mode: u32,
        program: u32,
        context_dma: u64,
    ) -> i32;
}

fn native_call(image: &mut [u64], mode: u32, profile: u32) -> i32 {
    // SAFETY: private aligned memory and simulated, disjoint DMA ranges.
    unsafe {
        gcl_gr_program(
            image.as_mut_ptr().cast(),
            size_of_val(image),
            DMA,
            (1 << 47) - 1,
            mode,
            profile,
            CONTEXT,
        )
    }
}

fn image_bytes(image: &mut [u64]) -> &mut [u8] {
    // SAFETY: a u64 slice has no padding and all bit patterns are valid.
    unsafe { std::slice::from_raw_parts_mut(image.as_mut_ptr().cast(), size_of_val(image)) }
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

fn fixtures() -> [Vec<u8>; 3] {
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
    [encode(&[Return(0)]), encode(&mul), encode(&full)]
}

#[test]
fn guarded_interpreter_matches_client_arithmetic() {
    for (profile, upload) in fixtures().into_iter().enumerate() {
        let plan = Plan::stage(&upload, TAG + profile as u32).unwrap();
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
fn client_store_and_native_profiles_match_through_completion() {
    let mut image = vec![u64::MAX; 15 * PAGE / 8];
    for (profile, upload) in fixtures().into_iter().enumerate() {
        let id = profile as u32;
        let plan = Plan::stage(&upload, TAG + id).unwrap();
        assert_eq!(native_call(&mut image, 1, id), 0);
        assert_eq!(native_call(&mut image, 0, id), 0);
        assert!(image_bytes(&mut image) == plan.image);
        assert_eq!(native_call(&mut image, 2, id), -84);
        plan.complete(&upload, &mut image).unwrap();
        let done = image.clone();
        assert_eq!(native_call(&mut image, 2, id), 0);
        assert_eq!(native_call(&mut image, 3, id), -1);
        assert!(image == done);
        image[7 * PAGE / 8] = u64::from(TAG + (id + 2) % 3).to_le();
        assert_eq!(native_call(&mut image, 2, id), -84);
        assert_eq!(native_call(&mut image, 3, id), (7 * PAGE) as i32);
    }
}

#[test]
fn client_defined_program_survives_upload_edits_and_rejects_replaced_handles() {
    use BinaryOp::*;
    const KEY: u32 = 0x5bad_f00d;
    let tag = TAG + 3;
    let mut upload = encode(&[
        Imm(2, KEY),
        Binary(Xor, 3, 0, 2),
        Binary(Shl, 4, 3, 1),
        Binary(Shr, 5, 3, 1),
        Binary(Lt, 6, 0, 2),
        Binary(Select, 6, 4, 5),
        Return(6),
    ]);
    // SAFETY: Entry is integer-only, as in Plan::stage.
    let mut entries: [program::Entry; 1] = unsafe { std::mem::zeroed() };
    let mut programs = program::Store::new(&mut entries);
    let id = programs.load(7, &upload).unwrap();
    let jobs = [Some(Job::Buffer(Buffer {
        kind: Kind::Program(id),
    }))];
    let mut app = App {
        jobs: &jobs,
        mem: Memory { programs },
    };
    upload[4] ^= 1; // valid replacement, same length
    program::verify(&upload).unwrap();
    let plan = Plan::from_store(&app.mem.programs, id, tag).unwrap();
    assert_eq!(app.unload(id), Err(BUSY));
    let mut snapshot = [0xa5; program::MAX];
    assert_eq!(app.mem.programs.snapshot(8, id, &mut snapshot), Err(STALE));
    assert_eq!(
        app.mem.programs.snapshot(7, id, &mut snapshot[..8]),
        Err(ENOSPC)
    );
    assert!(snapshot.iter().all(|&b| b == 0xa5));
    let len = app.mem.programs.snapshot(7, id, &mut snapshot).unwrap();
    assert!(snapshot[len..].iter().all(|&b| b == 0));
    let original = &snapshot[..len];
    assert_eq!(original, app.mem.programs.get(id).unwrap());
    let call = |m: &mut [u64], mode, code: &[u8]| {
        gr_stage::client_program(m, DMA, (1 << 47) - 1, mode, code, tag, CONTEXT)
    };
    let mut image = vec![u64::MAX; 15 * PAGE / 8];
    let clean = image.clone();
    for invalid in [&[][..], &original[..len - 1], &[0xff; 8], &[0; 16]] {
        assert_ne!(call(&mut image, 1, invalid), 0);
        assert!(image == clean);
    }
    assert_ne!(
        gr_stage::client_program(&mut image, DMA, (1 << 47) - 1, 1, original, 0, CONTEXT),
        0
    );
    assert!(image == clean);
    assert_eq!(call(&mut image, 1, original), 0);
    assert_eq!(call(&mut image, 0, original), 0);
    assert_ne!(call(&mut image, 2, original), 0);
    assert_ne!(call(&mut image, 0, &upload), 0);
    assert!(plan.complete(&upload, &mut image).is_none());
    assert!(image_bytes(&mut image) == plan.image);
    image_bytes(&mut image)[14 * PAGE + 4] ^= 1;
    let changed = image.clone();
    assert_ne!(call(&mut image, 0, original), 0);
    assert!(plan.complete(original, &mut image).is_none());
    assert!(image == changed);
    assert_eq!(call(&mut image, 1, original), 0);
    plan.complete(original, &mut image).unwrap();
    assert_eq!(call(&mut image, 2, original), 0);
    assert_eq!(call(&mut image, 3, original), -1);

    assert_ne!(
        gr_stage::client_program(
            &mut image,
            DMA,
            (1 << 47) - 1,
            2,
            original,
            tag + 1,
            CONTEXT
        ),
        0
    );
    let mut expected = plan.image.clone();
    for i in 0..N {
        let x = i.wrapping_mul(0x94d0_49bb) ^ 0x81ff_23ab;
        let shift = BASE.wrapping_add(i) & 31;
        let y = if x < KEY {
            (x ^ KEY) << shift
        } else {
            (x ^ KEY) >> shift
        };
        let at = 9 * PAGE + 4 * i as usize;
        assert_eq!(word(&expected, at), !y);
        expected[at..at + 4].copy_from_slice(&y.to_le_bytes());
    }
    expected[7 * PAGE..7 * PAGE + 4].copy_from_slice(&tag.to_le_bytes());
    assert!(image_bytes(&mut image) == expected);
    // Independent zlib.crc32 of the entire DST page, including its tail.
    // SAFETY: the aligned host image passed the completed-image check above.
    let crc = unsafe { gr_stage::gcl_gr_digest(image.as_ptr().cast(), 15 * PAGE, 0) };
    assert_eq!(crc, 0x72ea_def3);
    for at in [7 * PAGE, 9 * PAGE + 7, 10 * PAGE - 1, 14 * PAGE + 4] {
        image_bytes(&mut image)[at] ^= 1;
        assert_ne!(call(&mut image, 2, original), 0);
        assert_eq!(call(&mut image, 3, original), at as i32);
        image_bytes(&mut image)[at] ^= 1;
    }

    app.jobs = &[];
    app.unload(id).unwrap();
    assert_eq!(app.mem.programs.get(id), Err(STALE));
    let next = app.mem.programs.load(7, &upload).unwrap();
    assert_ne!(next, id);
    assert!(Plan::from_store(&app.mem.programs, id, tag).is_none());
    let mut replacement = [0; program::MAX];
    assert_eq!(
        app.mem.programs.snapshot(7, id, &mut replacement),
        Err(STALE)
    );
    assert_eq!(
        app.mem.programs.snapshot(7, next, &mut replacement),
        Ok(len)
    );
    assert_ne!(call(&mut image, 2, &replacement[..len]), 0);
    assert_eq!(call(&mut image, 2, original), 0);
    assert!(plan.checked(app.mem.programs.get(next).unwrap()).is_none());
    assert!(Plan::from_store(&app.mem.programs, next, tag + 1).is_some());
}

#[test]
fn reject_valid_but_different_store_upload_and_late_bytecode_edits() {
    let mut image = vec![0; 15 * PAGE / 8];
    let [_, upload, _] = fixtures();
    let mut different = upload.clone();
    different[4] ^= 1; // still a valid IMM, same length
    let plan = Plan::stage(&upload, TAG + 1).unwrap();
    let other = Plan::stage(&different, TAG + 1).unwrap();
    assert_eq!(native_call(&mut image, 1, 1), 0);
    assert_eq!(native_call(&mut image, 0, 1), 0);
    let pristine = image.clone();
    assert!(other.complete(&different, &mut image).is_none());
    assert!(plan.complete(&different, &mut image).is_none());
    assert!(image == pristine);
    let at = 14 * PAGE + 4;
    image_bytes(&mut image)[at] ^= 1;
    let changed = image.clone();
    assert!(plan.complete(&upload, &mut image).is_none());
    assert_eq!(native_call(&mut image, 0, 1), -84);
    assert!(image == changed);
    image.copy_from_slice(&pristine);
    plan.complete(&upload, &mut image).unwrap();
    image_bytes(&mut image)[at] ^= 1;
    assert_eq!(native_call(&mut image, 2, 1), -84);
    assert_eq!(native_call(&mut image, 3, 1), at as i32);
}

#[test]
fn reject_alias_permission_length_code_and_padding_mutations() {
    let upload = encode(&[Imm(2, 42), Return(2)]);
    let mut plan = Plan::stage(&upload, TAG).unwrap();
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
        assert!(Plan::stage(bad, TAG).is_none());
    }
}
