// SPDX-License-Identifier: GPL-2.0-only
//! Per-queue, offline GA10x compute admission. No GR hardware state, MMIO
//! or execution of SASS. The queue owns the GPFIFO lease and data mappings.
//! The loader checks program bytes. This gate reads the actual mapped
//! launch records, including the program-specific ABI and one-word release.
use super::{
    Access, BUSY, Chunk, DEPTH, EIO, EPROTO, INVALID, Issued, MASK, Mapping, Memory, PAGE, PUSH,
    RING, Result, SEM, STALE, compute, gpu,
    memory::{BYTECODE, CB, CODE, QMD},
};

#[cfg_attr(test, derive(Debug))]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Program {
    Transform,
    Interpreter {
        id: u64,
        registers: u32,
        instructions: u32,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Ready,
    Running,
    Faulted,
}

pub(super) struct Context<'a> {
    owner: u64,
    epoch: u64,
    control: &'a [Mapping; 3],
    program: &'a [Mapping; 2],
    last: u64,
    bound: Option<Program>,
    state: State,
}
const _: () = assert!(core::mem::size_of::<Context<'_>>() <= 96);

fn signal(m: &Memory<'_>) -> Result<u32> {
    let span = m.ctrl(m.control[2], SEM, 4, Access::ReadWrite)?;
    let raw = m.commands.get(span).ok_or(EPROTO)?;
    Ok(u32::from_le_bytes(raw.try_into().map_err(|_| EPROTO)?))
}

// Independently decode the ring address. A valid GPFIFO word alone does
// not grant authority over the page containing the push methods.
#[inline(never)]
fn methods(m: &Memory<'_>, slot: u32) -> Result<()> {
    const PUSH_BYTES: u32 = gpu::PUSH_WORDS as u32 * 4;
    const C7C0: [u32; gpu::PUSH_WORDS] = [
        0x2001_2000,
        0xc7c0,
        0x2002_20a8,
        0,
        0xfe00_0000,
        0x2002_21ec,
        0,
        0xff00_0000,
        0x2001_20ad,
        (QMD >> 8) as u32,
        0x2001_20b0,
        3,
    ];
    let entry = m.ctrl(
        m.control[0],
        RING + 8 * u64::from(slot),
        8,
        Access::ReadOnly,
    )?;
    let raw = m.commands.get(entry).ok_or(EPROTO)?;
    let gp = u64::from_le_bytes(raw.try_into().map_err(|_| EPROTO)?);
    let pb = gp & ((1 << 40) - 1);
    if !(PUSH..PUSH + DEPTH as u64 * PAGE).contains(&pb)
        || !pb.is_multiple_of(PAGE)
        || crate::gpfifo::encode(pb, PUSH_BYTES, false) != Some(gp)
    {
        return Err(EPROTO);
    }
    let span = m.ctrl(m.control[1], pb, PUSH_BYTES as usize, Access::ReadOnly)?;
    compute::check(m.commands.get(span).ok_or(EPROTO)?, &C7C0)
}

// Strict C7C0 QMDV03_00 profile from compute_ga10x. Scan in place, checking
// reserved words too, without a second launch image on the kernel stack.
#[inline(never)]
fn descriptor(raw: &[u8], grid: u32, registers: u32, tag: u32) -> Result<()> {
    if raw.len() != 4 * gpu::QMD_WORDS {
        return Err(EPROTO);
    }
    for (i, &w) in raw.as_chunks::<4>().0.iter().enumerate() {
        let expected = match i {
            4 => 0x40,
            5 => 0xfc00_0000,
            11 => 0x0401_0000,
            12 => grid,
            13 | 14 => 1,
            17 => 0x3404_0000,
            18 => 0x0080_0030,
            19 => 0x0001_0001,
            20 => 0x0002_0001 | (registers << 8),
            24 => SEM as u32,
            25 => 0x4088_0000 | (SEM >> 32) as u32,
            26 => tag,
            32 => CB as u32,
            33 => 0x00c4_0000 | (CB >> 32) as u32,
            48 => CODE as u32,
            49 => (CODE >> 32) as u32,
            51 => 0x8600_0000,
            _ => 0,
        };
        if u32::from_le_bytes(w) != expected {
            return Err(EPROTO);
        }
    }
    Ok(())
}

#[inline(never)]
fn parameters(raw: &[u8], part: Chunk, base: u32, bytecode: u64) -> Result<()> {
    if raw.len() != 4 * gpu::CB_WORDS {
        return Err(EPROTO);
    }
    let n = part.len / 4;
    for (i, &w) in raw.as_chunks::<4>().0.iter().enumerate() {
        let expected = match i * 4 {
            0 => 128,
            4 | 8 | 16 | 20 => 1,
            12 => n.div_ceil(128),
            0x18 => 0xfe00_0000,
            0x20 => 0xff00_0000,
            0x160 => part.src as u32,
            0x164 => (part.src >> 32) as u32,
            0x168 => part.dst as u32,
            0x16c => (part.dst >> 32) as u32,
            0x170 => n,
            0x174 => base,
            0x178 => bytecode as u32,
            0x17c => (bytecode >> 32) as u32,
            _ => 0,
        };
        if u32::from_le_bytes(w) != expected {
            return Err(EPROTO);
        }
    }
    Ok(())
}

fn validate(m: &Memory<'_>, prog: Program, part: Chunk, done: u64, tag: u32) -> Result<()> {
    let bytes = u64::from(part.len);
    if !(4..=PAGE).contains(&bytes)
        || (bytes | done | part.src | part.dst) & 3 != 0
        || part.src.abs_diff(part.dst) < bytes
    {
        return Err(EPROTO);
    }
    for va in [part.src, part.dst] {
        if !(QMD + PAGE..1 << 49).contains(&va) || va % PAGE > PAGE - bytes {
            return Err(EPROTO);
        }
    }
    let base = u32::try_from(done / 4).map_err(|_| EPROTO)?;
    let [code, qmd] = *m.program;
    m.ctrl(code, CODE, PAGE as usize, Access::ReadOnly)?;
    let (registers, bytecode) = match prog {
        Program::Transform => (10, 0),
        Program::Interpreter {
            id,
            registers,
            instructions,
        } => {
            // Exact ptxas resource count for the offline SM86 interpreter.
            if id == 0 || registers != 23 || !(1..=256).contains(&instructions) {
                return Err(EPROTO);
            }
            let size = instructions as usize * 8;
            if m.programs.get(id)?.len() != size {
                return Err(STALE);
            }
            m.ctrl(code, BYTECODE, size, Access::ReadOnly)?;
            (registers, BYTECODE)
        }
    };
    let desc = m.ctrl(qmd, QMD, gpu::QMD_WORDS * 4, Access::ReadWrite)?;
    let cb = m.ctrl(code, CB, gpu::CB_WORDS * 4, Access::ReadOnly)?;
    descriptor(
        m.commands.get(desc).ok_or(EPROTO)?,
        (part.len / 4).div_ceil(128),
        registers,
        tag,
    )?;
    parameters(m.commands.get(cb).ok_or(EPROTO)?, part, base, bytecode)
}

impl<'a> Context<'a> {
    pub(super) fn new(m: &Memory<'a>, epoch: u64) -> Result<Self> {
        if epoch == 0 || m.owner == 0 {
            return Err(INVALID);
        }
        m.validate()?;
        Ok(Self {
            owner: m.owner,
            epoch,
            control: m.control,
            program: m.program,
            last: 0,
            bound: None,
            state: State::Ready,
        })
    }

    fn owns(&self, m: &Memory<'_>) -> bool {
        self.owner == m.owner
            && core::ptr::eq(self.control, m.control)
            && core::ptr::eq(self.program, m.program)
    }

    fn accepts(&self, m: &Memory<'_>, issue: Issued) -> bool {
        let t = issue.packet;
        self.owns(m)
            && issue.epoch == self.epoch
            && issue.ring == self.control[0]
            && t.fence != 0
            && u64::from(t.slot) == ((t.fence - 1) & MASK)
    }

    /// A copy may have advanced the queue timeline since the last GR job.
    /// Only a completed launch can be followed by another program.
    pub(super) fn begin(
        &mut self,
        m: &Memory<'_>,
        issue: Issued,
        program: Program,
        part: Chunk,
        done: u64,
    ) -> Result<()> {
        if !self.accepts(m, issue) || issue.packet.fence <= self.last {
            return Err(STALE);
        }
        match self.state {
            State::Running => return Err(BUSY),
            State::Faulted => return Err(EIO),
            State::Ready => {}
        }
        // The packet has already been staged. Any malformed image requires
        // quiescence and a fresh epoch; it cannot be retried in place.
        self.state = State::Faulted;
        if let (Some(Program::Interpreter { id: old, .. }), Program::Interpreter { id, .. }) =
            (self.bound, program)
            && old == id
            && self.bound != Some(program)
        {
            return Err(STALE);
        }
        let t = issue.packet;
        if signal(m)? != (t.fence - 1) as u32 {
            return Err(EPROTO);
        }
        methods(m, t.slot)?;
        validate(m, program, part, done, t.fence as u32)?;
        self.bound = Some(program);
        self.last = t.fence;
        self.state = State::Running;
        Ok(())
    }

    pub(super) fn finish(&mut self, m: &Memory<'_>, issue: Issued) -> Result<()> {
        if self.state != State::Running
            || !self.accepts(m, issue)
            || issue.packet.fence != self.last
        {
            return Err(STALE);
        }
        self.state = State::Faulted;
        if signal(m)? != self.last as u32 {
            return Err(EIO);
        }
        self.state = State::Ready;
        Ok(())
    }

    pub(super) fn fault(&mut self) {
        self.state = State::Faulted;
    }

    /// The serialized caller first stops the offline executor, then validates
    /// all retirement spans. Clear controls and replace the ring on success.
    /// A hardware reset would need separate proof of quiescence.
    pub(super) fn reset(&mut self, m: &Memory<'_>, epoch: u64) -> Result<()> {
        if !self.owns(m) || self.epoch.checked_add(1) != Some(epoch) {
            return Err(STALE);
        }
        m.validate()?;
        self.epoch = epoch;
        self.last = 0;
        self.bound = None;
        self.state = State::Ready;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Kind, Scratch};
    use super::*;
    use crate::queue::Ticket;

    const PART: Chunk = Chunk {
        src: 0x20_0004,
        dst: 0x20_1008,
        len: 129 * 4,
    };
    const DONE: u64 = 44;
    fn interpreter(m: &mut Memory<'_>) -> Program {
        let mut bytes = [0u8; 256 * 8];
        for op in bytes[..255 * 8].as_chunks_mut::<8>().0 {
            op[0] = 1;
        }
        let id = m.programs.load(m.owner, &bytes).unwrap();
        Program::Interpreter {
            id,
            registers: 23,
            instructions: 256,
        }
    }

    fn scratch() -> Box<Scratch> {
        // SAFETY: like the driver's vzalloc, Scratch permits all-zero storage.
        unsafe { Box::<Scratch>::new_zeroed().assume_init() }
    }

    fn addr(va: u64) -> usize {
        (va - RING) as usize
    }

    fn release(m: &mut Memory<'_>, fence: u64) {
        m.commands[addr(SEM)..addr(SEM) + 4].copy_from_slice(&(fence as u32).to_le_bytes());
    }

    // Test the admission gate independently of the executor and fault injector.
    // Use the real loader. No code or bytecode is executed here.
    fn stage(m: &mut Memory<'_>, epoch: u64, fence: u64, p: Program) -> Issued {
        let slot = ((fence - 1) & MASK) as u32;
        let gp = crate::gpfifo::encode(PUSH, 48, false).unwrap();
        let start = slot as usize * 8;
        m.commands[start..start + 8].copy_from_slice(&gp.to_le_bytes());
        let kind = match p {
            Program::Transform => Kind::Transform,
            Program::Interpreter { id, .. } => Kind::Program(id),
        };
        compute::stage(
            m,
            addr(PUSH)..addr(PUSH) + 48,
            PART,
            DONE,
            fence as u32,
            kind,
        )
        .unwrap();
        release(m, fence - 1);
        Issued {
            ring: m.control[0],
            epoch,
            packet: Ticket { slot, fence },
        }
    }

    #[test]
    fn switches_only_after_completion_and_checks_full_fence_across_wrap_and_copy_gaps() {
        let mut s = scratch();
        let mut data = vec![0u8; 8192];
        let (mut m, _, _) = Memory::new(7, 11, &mut s, &mut data).unwrap();
        let mut g = Context::new(&m, 1).unwrap();
        let vm = interpreter(&mut m);
        for (fence, p) in [
            (1, Program::Transform),
            (3, vm),
            (1 << 32, vm),
            ((1 << 32) + 1, Program::Transform),
        ] {
            let t = stage(&mut m, 1, fence, p);
            assert_eq!(g.finish(&m, t), Err(STALE));
            g.begin(&m, t, p, PART, DONE).unwrap();
            assert_eq!(g.bound, Some(p));
            let mut next = t;
            next.packet.fence += 1;
            next.packet.slot = (next.packet.slot + 1) & MASK as u32;
            assert_eq!(g.begin(&m, next, vm, PART, DONE), Err(BUSY));
            release(&mut m, fence);
            let mut alias = t;
            alias.packet.fence += 1 << 32;
            assert_eq!(g.finish(&m, alias), Err(STALE));
            g.finish(&m, t).unwrap();
            assert_eq!(g.finish(&m, t), Err(STALE));
            assert_eq!(g.begin(&m, t, p, PART, DONE), Err(STALE));
        }
    }

    #[test]
    fn owner_control_and_epoch_must_match_before_recovery_or_retirement() {
        let (mut s, mut other) = (scratch(), scratch());
        let (mut data, mut alt) = (vec![0; 8192], vec![0; 8192]);
        let (mut m, _, _) = Memory::new(7, 11, &mut s, &mut data).unwrap();
        let (mut foreign, _, _) = Memory::new(8, 11, &mut other, &mut alt).unwrap();
        assert!(matches!(Context::new(&m, 0), Err(INVALID)));
        let mut g = Context::new(&m, 1).unwrap();
        let vm = interpreter(&mut m);
        let foreign_vm = interpreter(&mut foreign);
        let old = stage(&mut m, 1, 1, vm);
        let other = stage(&mut foreign, 1, 1, foreign_vm);
        assert_eq!(g.begin(&foreign, other, foreign_vm, PART, DONE), Err(STALE));
        m.owner = 12;
        assert_eq!(g.begin(&m, old, vm, PART, DONE), Err(STALE));
        m.owner = 11;
        g.begin(&m, old, vm, PART, DONE).unwrap();
        g.fault();
        release(&mut m, 1);
        assert_eq!(g.finish(&m, old), Err(STALE));
        assert_eq!(g.reset(&foreign, 2), Err(STALE));
        assert_eq!(g.reset(&m, 3), Err(STALE));
        let index = (QMD / PAGE) as usize;
        let saved = std::mem::take(&mut m.space.test_page(4)[index]);
        assert!(g.reset(&m, 2).is_err());
        assert_eq!(g.epoch, 1);
        m.space.test_page(4)[index] = saved;
        g.reset(&m, 2).unwrap();
        assert!(g.bound.is_none());
        m.commands.fill(0);
        let fresh = stage(&mut m, 2, 1, vm);
        g.begin(&m, fresh, vm, PART, DONE).unwrap();
        release(&mut m, 1);
        assert_eq!(g.finish(&m, old), Err(STALE));
        g.finish(&m, fresh).unwrap();
        let next = stage(&mut m, 2, 2, vm);
        g.begin(&m, next, vm, PART, DONE).unwrap();
        assert_eq!(g.finish(&m, next), Err(EIO)); // semaphore has not advanced
        release(&mut m, 2);
        assert_eq!(g.finish(&m, next), Err(STALE));
    }

    #[test]
    fn every_staged_control_word_is_checked_before_execution() {
        let mut s = scratch();
        let mut data = vec![0xab; 8192];
        let (mut m, _, _) = Memory::new(7, 11, &mut s, &mut data).unwrap();
        let mut g = Context::new(&m, 1).unwrap();
        let vm = interpreter(&mut m);
        for (va, words) in [(RING, 2), (PUSH, 12), (CB, 96), (QMD, 64), (SEM, 1)] {
            for word in 0..words {
                let t = stage(&mut m, g.epoch, 1, vm);
                let at = addr(va) + word * 4;
                m.commands[at] ^= 1;
                assert_eq!(g.begin(&m, t, vm, PART, DONE), Err(EPROTO));
                m.commands[at] ^= 1;
                assert_eq!(g.begin(&m, t, vm, PART, DONE), Err(EIO));
                g.reset(&m, g.epoch + 1).unwrap();
            }
        }
        assert!(m.data.iter().all(|&byte| byte == 0xab));
    }

    #[test]
    fn interpreter_limits_and_stale_program_metadata() {
        let mut s = scratch();
        let mut data = vec![0u8; 8192];
        let (mut m, _, _) = Memory::new(8, 1, &mut s, &mut data).unwrap();
        let mut g = Context::new(&m, 1).unwrap();
        let vm = interpreter(&mut m);
        for (id, registers, instructions) in [(0, 23, 1), (1, 10, 1), (1, 23, 0), (1, 23, 257)] {
            let p = Program::Interpreter {
                id,
                registers,
                instructions,
            };
            let t = stage(&mut m, g.epoch, 1, vm);
            assert_eq!(g.begin(&m, t, p, PART, DONE), Err(EPROTO));
            g.reset(&m, g.epoch + 1).unwrap();
        }
        let t = stage(&mut m, g.epoch, 1, vm);
        let unknown = Program::Interpreter {
            id: 7,
            registers: 23,
            instructions: 256,
        };
        assert_eq!(g.begin(&m, t, unknown, PART, DONE), Err(STALE));
        g.reset(&m, g.epoch + 1).unwrap();
        let t = stage(&mut m, g.epoch, 1, vm);
        g.begin(&m, t, vm, PART, DONE).unwrap();
        release(&mut m, 1);
        g.finish(&m, t).unwrap();
        let Program::Interpreter { id, .. } = vm else {
            unreachable!()
        };
        let changed = Program::Interpreter {
            id,
            registers: 23,
            instructions: 1,
        };
        let t = stage(&mut m, g.epoch, 2, vm);
        assert_eq!(g.begin(&m, t, changed, PART, DONE), Err(STALE));
    }
}
