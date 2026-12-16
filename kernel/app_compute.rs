// SPDX-License-Identifier: GPL-2.0-only
//! Two offline shader profiles. Each GPFIFO slot owns CODE, CB0, bytecode
//! and QMD pages until retirement. The push lease can have a different index.
//! The CPU executor consumes validated parameters, never untrusted ISA.
use super::{Access, Chunk, EPROTO, Kind, Memory, Result, SEM, gpu, gr, memory::image, program};
use core::ops::Range;

const PROGRAM: &[u8; 512] = include_bytes!("transform.sm86");
const INTERPRETER: &[u8; 2048] = include_bytes!("interpreter.sm86");
pub(super) fn profile(m: &Memory<'_>, kind: Kind) -> Result<gr::Program> {
    match kind {
        Kind::Copy => Err(EPROTO),
        Kind::Transform => Ok(gr::Program::Transform),
        Kind::Program(id) => Ok(gr::Program::Interpreter {
            id,
            registers: program::REGISTERS,
            instructions: (m.programs.get(id)?.len() / 8) as u32,
        }),
    }
}
fn shader(kind: Kind) -> Result<&'static [u8]> {
    match kind {
        Kind::Copy => Err(EPROTO),
        Kind::Transform => Ok(PROGRAM),
        Kind::Program(_) => Ok(INTERPRETER),
    }
}
#[derive(Clone, Copy)]
struct Image {
    push: [u32; gpu::PUSH_WORDS],
    qmd: [u32; gpu::QMD_WORDS],
    cb: [u32; gpu::CB_WORDS],
}
impl Image {
    fn build(
        &mut self,
        c: Chunk,
        done: u64,
        tag: u32,
        kind: Kind,
        &[code, constants, bytecode, qmd]: &[u64; 4],
    ) -> Result<()> {
        if (done | u64::from(c.len)) & 3 != 0 {
            return Err(EPROTO);
        }
        let launch = gpu::Launch {
            code,
            constants,
            qmd,
            signal: SEM,
            src: c.src,
            dst: c.dst,
            count: c.len / 4,
            base: u32::try_from(done / 4).map_err(|_| EPROTO)?,
            tag,
        };
        launch.encode(&mut self.push, &mut self.qmd, &mut self.cb)?;
        if let Kind::Program(_) = kind {
            self.cb[0x178 / 4] = bytecode as u32;
            self.cb[0x17c / 4] = (bytecode >> 32) as u32;
            self.qmd[20] = (self.qmd[20] & !(0xff << 8)) | (program::REGISTERS << 8);
        }
        Ok(())
    }
    #[inline(never)]
    fn empty() -> Self {
        static EMPTY: Image = Image {
            push: [0; gpu::PUSH_WORDS],
            qmd: [0; gpu::QMD_WORDS],
            cb: [0; gpu::CB_WORDS],
        };
        EMPTY
    }
}
pub(super) fn store(data: &mut [u8], span: Range<usize>, words: &[u32]) -> Result<()> {
    let target = data.get_mut(span).ok_or(EPROTO)?;
    if target.len() != core::mem::size_of_val(words) {
        return Err(EPROTO);
    }
    for (slot, word) in target.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        *slot = word.to_le_bytes();
    }
    Ok(())
}
pub(super) fn check(raw: &[u8], expected: &[u32]) -> Result<()> {
    if raw.len() != core::mem::size_of_val(expected)
        || raw
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(u32::from_le_bytes)
            .ne(expected.iter().copied())
    {
        return Err(EPROTO);
    }
    Ok(())
}
struct Regions {
    code: Range<usize>,
    ops: Range<usize>,
    cb: Range<usize>,
    qmd: Range<usize>,
}
fn regions(m: &Memory<'_>, kind: Kind, &[code, cb, bytecode, qmd]: &[u64; 4]) -> Result<Regions> {
    let [program, descriptor] = *m.program;
    Ok(Regions {
        code: m.ctrl(program, code, shader(kind)?.len(), Access::ReadOnly)?,
        ops: match kind {
            Kind::Program(id) => m.ctrl(
                program,
                bytecode,
                m.programs.get(id)?.len(),
                Access::ReadOnly,
            )?,
            _ => 0..0,
        },
        cb: m.ctrl(program, cb, 4 * gpu::CB_WORDS, Access::ReadOnly)?,
        qmd: m.ctrl(descriptor, qmd, 4 * gpu::QMD_WORDS, Access::ReadWrite)?,
    })
}
#[inline(never)]
pub(super) fn stage(
    m: &mut Memory<'_>,
    push: Range<usize>,
    c: Chunk,
    done: u64,
    tag: u32,
    kind: Kind,
    slot: u32,
) -> Result<()> {
    let pages = image(slot)?;
    let r = regions(m, kind, &pages)?;
    let mut image = Image::empty();
    image.build(c, done, tag, kind, &pages)?;
    super::io::transfer(m.commands.get_mut(r.code).ok_or(EPROTO)?, shader(kind)?)?;
    if let Kind::Program(id) = kind {
        super::io::transfer(
            m.commands.get_mut(r.ops).ok_or(EPROTO)?,
            m.programs.get(id)?,
        )?;
    }
    store(m.commands, r.cb, &image.cb)?;
    store(m.commands, r.qmd, &image.qmd)?;
    store(m.commands, push, &image.push)
}

fn read(words: &[u8], i: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        *words.as_chunks::<4>().0.get(i).ok_or(EPROTO)?,
    ))
}
pub(super) struct Parameters {
    ops: Range<usize>,
    blocks: u32,
    threads: u32,
    count: u32,
    base: u32,
}

// Verify the entire staged image, then decode the actual geometry and
// parameters from the MMU-selected pages before any destination write.
#[inline(never)]
pub(super) fn validate(
    m: &Memory<'_>,
    push: &[u8],
    c: Chunk,
    done: u64,
    tag: u32,
    kind: Kind,
    slot: u32,
) -> Result<Parameters> {
    let pages = image(slot)?;
    let r = regions(m, kind, &pages)?;
    let mut image = Image::empty();
    image.build(c, done, tag, kind, &pages)?;
    check(push, &image.push)?;
    let desc = m.commands.get(r.qmd).ok_or(EPROTO)?;
    let cb = m.commands.get(r.cb).ok_or(EPROTO)?;
    check(desc, &image.qmd)?;
    check(cb, &image.cb)?;
    if let Kind::Program(id) = kind {
        let raw = m.commands.get(r.ops.clone()).ok_or(EPROTO)?;
        if raw != m.programs.get(id)? {
            return Err(EPROTO);
        }
        program::verify(raw).map_err(|_| EPROTO)?;
    }
    if m.commands.get(r.code) != Some(shader(kind)?)
        || read(push, 1)? != 0xc7c0
        || u64::from(read(push, 9)?) << 8 != pages[3]
        || read(desc, 26)? != tag
    {
        return Err(EPROTO);
    }
    let addr =
        |i| -> Result<u64> { Ok(u64::from(read(cb, i)?) | (u64::from(read(cb, i + 1)?) << 32)) };
    let blocks = read(desc, 12)?;
    let threads = read(desc, 18)? >> 16;
    let count = read(cb, 0x170 / 4)?;
    let base = read(cb, 0x174 / 4)?;
    if threads != 128
        || blocks != count.div_ceil(128)
        || count != c.len / 4
        || u64::from(base) * 4 != done
        || addr(0x160 / 4)? != c.src
        || addr(0x168 / 4)? != c.dst
    {
        return Err(EPROTO);
    }
    Ok(Parameters {
        ops: r.ops,
        blocks,
        threads,
        count,
        base,
    })
}

// CPU semantics of the selected program, consuming the verified mapped bytes.
pub(super) fn execute(
    m: &mut Memory<'_>,
    src: Range<usize>,
    dst: Range<usize>,
    p: Parameters,
) -> Result<()> {
    let data = &mut *m.data;
    let code = m.commands.get(p.ops).ok_or(EPROTO)?;
    if src.start & 3 != 0
        || dst.start & 3 != 0
        || src.end.checked_sub(src.start) != Some(p.count as usize * 4)
        || dst.end.checked_sub(dst.start) != Some(p.count as usize * 4)
        || src.end > data.len()
        || dst.end > data.len()
        || !(src.end <= dst.start || dst.end <= src.start)
    {
        return Err(EPROTO);
    }
    for block in 0..p.blocks {
        for lane in 0..p.threads {
            let index = block * p.threads + lane;
            if index >= p.count {
                break;
            }
            let i = index as usize;
            let x = read(data, src.start / 4 + i)?;
            let lane_index = p.base.wrapping_add(index);
            let value = if code.is_empty() {
                x.wrapping_mul(1664525).wrapping_add(1013904223) ^ lane_index
            } else {
                program::run(code, x, lane_index)?
            };
            *data
                .as_chunks_mut::<4>()
                .0
                .get_mut(dst.start / 4 + i)
                .ok_or(EPROTO)? = value.to_le_bytes();
        }
    }
    Ok(())
}
