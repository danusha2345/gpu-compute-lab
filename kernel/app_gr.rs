// SPDX-License-Identifier: GPL-2.0-only
//! Per-queue, offline GA10x compute admission. No GR hardware state, MMIO
//! or execution of SASS. The queue owns the GPFIFO lease and data mappings.
//! The loader checks program bytes. This gate reads each mapped launch,
//! keeps its control pages live, and admits one ordered release at a time.
//! The shared semaphore is sampled by the serialized CPU executor after
//! EVERY command. Real GR would need channel/context provisioning, enforced
//! mappings and an independently verified completion and reset protocol.
//! These checks establish no hardware context or proof of DMA quiescence.
use super::{
    Access, BUSY, Chunk, DEPTH, EIO, EPROTO, INVALID, Issued, MASK, Mapping, Memory, PAGE, PUSH,
    RING, Result, SEM, STALE, compute, gpu,
    memory::{CODE, QMD, image},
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

pub(super) struct Context<'a> {
    owner: u64,
    epoch: u64,
    control: &'a [Mapping; 3],
    program: &'a [Mapping; 2],
    // Live tickets form a contiguous interval ending at last. Epoch, ring
    // and owner are fixed for the interval; slot = (fence - 1) & MASK.
    last: u64,
    pending: u32,
    // Encoded push lease + 1 per GPFIFO slot. Zero means free.
    push: [u8; DEPTH],
    faulted: bool,
}
const _: () = assert!(core::mem::size_of::<Context<'_>>() <= 96);
const _: () = assert!(DEPTH.is_power_of_two() && DEPTH <= u8::MAX as usize);
const CONTROL_END: u64 = QMD + DEPTH as u64 * PAGE;
const _: () = assert!(QMD == CODE + 3 * DEPTH as u64 * PAGE && CONTROL_END <= 1 << 40);

// The read-only program run must be partitioned into non-overlapping
// triplets. QMDs have their own writable run, reachable via SEND_PCAS_A.
// Memory::validate checks the actual page walks and access rights.
fn resources(m: &Memory<'_>) -> Result<()> {
    for slot in 0..DEPTH as u32 {
        let off = u64::from(slot) * PAGE;
        let code = CODE + 3 * off;
        let [isa, cb, ops, desc] = image(slot)?;
        if isa != code || cb != code + PAGE || ops != code + 2 * PAGE || desc != QMD + off {
            return Err(EPROTO);
        }
    }
    m.validate()
}

fn signal(m: &Memory<'_>) -> Result<u32> {
    let span = m.ctrl(m.control[2], SEM, 4, Access::ReadWrite)?;
    let raw = m.commands.get(span).ok_or(EPROTO)?;
    Ok(u32::from_le_bytes(raw.try_into().map_err(|_| EPROTO)?))
}

// Independently decode the ring address. A valid GPFIFO word alone does
// not grant authority over the page containing the push methods.
#[inline(never)]
fn methods(m: &Memory<'_>, slot: u32, qmd: u64) -> Result<u8> {
    const PUSH_BYTES: u32 = gpu::PUSH_WORDS as u32 * 4;
    let c7c0: [u32; gpu::PUSH_WORDS] = [
        0x2001_2000,
        0xc7c0,
        0x2002_20a8,
        0,
        0xfe00_0000,
        0x2002_21ec,
        0,
        0xff00_0000,
        0x2001_20ad,
        (qmd >> 8) as u32,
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
    compute::check(m.commands.get(span).ok_or(EPROTO)?, &c7c0)?;
    Ok(((pb - PUSH) / PAGE + 1) as u8)
}

// Strict C7C0 QMDV03_00 profile from compute_ga10x. Scan in place, checking
// reserved words too, without a second launch image on the kernel stack.
#[inline(never)]
fn descriptor(raw: &[u8], grid: u32, registers: u32, tag: u32, code: u64, cb: u64) -> Result<()> {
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
            32 => cb as u32,
            33 => 0x00c4_0000 | (cb >> 32) as u32,
            48 => code as u32,
            49 => (code >> 32) as u32,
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

fn validate(
    m: &Memory<'_>,
    prog: Program,
    part: Chunk,
    done: u64,
    tag: u32,
    [code, cb, ops, qmd]: [u64; 4],
) -> Result<()> {
    let bytes = u64::from(part.len);
    if !(4..=PAGE).contains(&bytes)
        || (bytes | done | part.src | part.dst) & 3 != 0
        || part.src.abs_diff(part.dst) < bytes
    {
        return Err(EPROTO);
    }
    for va in [part.src, part.dst] {
        if !(CONTROL_END..1 << 49).contains(&va) || va % PAGE > PAGE - bytes {
            return Err(EPROTO);
        }
    }
    let base = u32::try_from(done / 4).map_err(|_| EPROTO)?;
    let [program, descriptors] = *m.program;
    m.ctrl(program, code, PAGE as usize, Access::ReadOnly)?;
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
            m.ctrl(program, ops, size, Access::ReadOnly)?;
            (registers, ops)
        }
    };
    let desc = m.ctrl(descriptors, qmd, gpu::QMD_WORDS * 4, Access::ReadWrite)?;
    let params = m.ctrl(program, cb, gpu::CB_WORDS * 4, Access::ReadOnly)?;
    descriptor(
        m.commands.get(desc).ok_or(EPROTO)?,
        (part.len / 4).div_ceil(128),
        registers,
        tag,
        code,
        cb,
    )?;
    parameters(m.commands.get(params).ok_or(EPROTO)?, part, base, bytecode)
}

impl<'a> Context<'a> {
    pub(super) fn new(m: &Memory<'a>, epoch: u64) -> Result<Self> {
        if epoch == 0 || m.owner == 0 {
            return Err(INVALID);
        }
        resources(m)?;
        Ok(Self {
            owner: m.owner,
            epoch,
            control: m.control,
            program: m.program,
            last: 0,
            pending: 0,
            push: [0; DEPTH],
            faulted: false,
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

    /// Copies may advance the timeline between drained batches. Once a
    /// batch is live, every consecutive launch owns a separate image.
    pub(super) fn begin(
        &mut self,
        m: &Memory<'_>,
        issue: Issued,
        program: Program,
        part: Chunk,
        done: u64,
    ) -> Result<()> {
        let t = issue.packet;
        if !self.accepts(m, issue) || t.fence <= self.last {
            return Err(STALE);
        }
        if self.faulted {
            return Err(EIO);
        }
        if self.pending as usize >= DEPTH {
            return Err(BUSY);
        }
        if self.pending != 0 && t.fence - 1 != self.last {
            return Err(STALE);
        }
        // The packet has already been staged. Any malformed image requires
        // quiescence and a fresh epoch; it cannot be retried in place.
        self.faulted = true;
        if self.pending == 0 && signal(m)? != (t.fence - 1) as u32 {
            return Err(EPROTO);
        }
        let pages = image(t.slot)?;
        let lease = methods(m, t.slot, pages[3])?;
        if self.push.contains(&lease) {
            return Err(EPROTO);
        }
        let slot = self.push.get_mut(t.slot as usize).ok_or(EPROTO)?;
        if *slot != 0 {
            return Err(EPROTO);
        }
        validate(m, program, part, done, t.fence as u32, pages)?;
        *slot = lease;
        self.last = t.fence;
        self.pending += 1;
        self.faulted = false;
        Ok(())
    }

    pub(super) fn finish(&mut self, m: &Memory<'_>, issue: Issued) -> Result<()> {
        if self.faulted
            || self.pending == 0
            || !self.accepts(m, issue)
            || self.last.checked_sub(u64::from(self.pending - 1)) != Some(issue.packet.fence)
        {
            return Err(STALE);
        }
        self.faulted = true;
        let lease = self
            .push
            .get_mut(issue.packet.slot as usize)
            .ok_or(EPROTO)?;
        if *lease == 0 || signal(m)? != issue.packet.fence as u32 {
            return Err(EIO);
        }
        *lease = 0;
        self.pending -= 1;
        self.faulted = false;
        Ok(())
    }

    pub(super) fn fault(&mut self) {
        self.faulted = true;
    }

    /// The serialized caller first stops the offline executor, then validates
    /// all retirement spans. Clear controls and replace the ring on success.
    /// A hardware reset would need separate proof of quiescence.
    pub(super) fn reset(&mut self, m: &Memory<'_>, epoch: u64) -> Result<()> {
        if !self.owns(m) || self.epoch.checked_add(1) != Some(epoch) {
            return Err(STALE);
        }
        resources(m)?;
        self.epoch = epoch;
        self.last = 0;
        self.push = [0; DEPTH];
        self.pending = 0;
        self.faulted = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Kind, Scratch, memory::CB};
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

    fn kind(p: Program) -> Kind {
        match p {
            Program::Transform => Kind::Transform,
            Program::Interpreter { id, .. } => Kind::Program(id),
        }
    }

    // Test the admission gate independently of the executor and fault injector.
    // A drained queue can have a gap due to previously retired CE work.
    fn stage(m: &mut Memory<'_>, epoch: u64, fence: u64, p: Program) -> Issued {
        release(m, fence - 1);
        publish(m, epoch, fence, p, PUSH)
    }

    // Publishing does not advance the shared semaphore.
    fn publish(m: &mut Memory<'_>, epoch: u64, fence: u64, p: Program, pb: u64) -> Issued {
        let slot = ((fence - 1) & MASK) as u32;
        let gp = crate::gpfifo::encode(pb, 48, false).unwrap();
        let start = slot as usize * 8;
        m.commands[start..start + 8].copy_from_slice(&gp.to_le_bytes());
        compute::stage(
            m,
            addr(pb)..addr(pb) + 48,
            PART,
            DONE,
            fence as u32,
            kind(p),
            slot,
        )
        .unwrap();
        Issued {
            ring: m.control[0],
            epoch,
            packet: Ticket { slot, fence },
        }
    }

    #[test]
    fn full_fences_across_wrap_and_copy_gaps_but_no_gap_with_live_gr() {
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
            assert_eq!(g.pending, 1);
            let mut next = t;
            next.packet.fence += 2;
            next.packet.slot = (next.packet.slot + 2) & MASK as u32;
            assert_eq!(g.begin(&m, next, vm, PART, DONE), Err(STALE));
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
    fn independent_images_survive_full_window_wrap_and_incremental_reuse() {
        // Exercise every GR record directly. NvRing itself keeps one GET/PUT
        // slot empty, so the queue above this layer can publish DEPTH-1.
        let mut s = scratch();
        let mut data = vec![0u8; 8192];
        let (mut m, _, _) = Memory::new(7, 11, &mut s, &mut data).unwrap();
        let mut g = Context::new(&m, 1).unwrap();
        let first = (1u64 << 32) - 2;
        release(&mut m, first - 1);
        let mut records = Vec::new();
        for i in 0..DEPTH {
            let p = if i % 2 == 0 {
                Program::Transform
            } else {
                // Each uploaded program returns its own constant.
                let bytes = [1, 0, 0, 0, i as u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
                let id = m.programs.load(m.owner, &bytes).unwrap();
                compute::profile(&m, Kind::Program(id)).unwrap()
            };
            let pb = PUSH + i as u64 * PAGE;
            let t = publish(&mut m, 1, first + i as u64, p, pb);
            g.begin(&m, t, p, PART, DONE).unwrap();
            records.push((t, p, pb));
        }
        assert_eq!(signal(&m), Ok((first - 1) as u32));
        let mut ninth = records[0].0;
        ninth.packet.fence += DEPTH as u64;
        assert_eq!(
            g.begin(&m, ninth, Program::Transform, PART, DONE),
            Err(BUSY)
        );
        for i in 0..=DEPTH {
            let (t, p, pb) = records[i];
            if let Some(&(later, _, _)) = records.get(i + 1) {
                assert_eq!(g.finish(&m, later), Err(STALE));
            }
            let push = &m.commands[addr(pb)..addr(pb) + 48];
            let params = compute::validate(
                &m,
                push,
                PART,
                DONE,
                t.packet.fence as u32,
                kind(p),
                t.packet.slot,
            )
            .unwrap();
            let n = PART.len as usize;
            compute::execute(&mut m, 4..4 + n, 4104..4104 + n, params).unwrap();
            for (lane, word) in m.data[4104..4104 + n].as_chunks::<4>().0.iter().enumerate() {
                let expected = match p {
                    Program::Transform => 1013904223 ^ (DONE as u32 / 4 + lane as u32),
                    Program::Interpreter { .. } => i as u32,
                };
                assert_eq!(u32::from_le_bytes(*word), expected);
            }
            release(&mut m, t.packet.fence);
            g.finish(&m, t).unwrap();
            if i == 0 {
                let next = publish(&mut m, 1, ninth.packet.fence, Program::Transform, pb);
                assert_eq!(next, ninth);
                g.begin(&m, next, Program::Transform, PART, DONE).unwrap();
                records.push((next, Program::Transform, pb));
                assert_eq!(g.finish(&m, t), Err(STALE));
            }
        }
        assert_eq!(g.pending, 0);
        assert_eq!(g.push, [0; DEPTH]);
    }

    #[test]
    fn foreign_image_or_live_push_reuse_faults_the_entire_batch() {
        let mut s = scratch();
        let mut data = vec![0u8; 8192];
        let (mut m, _, _) = Memory::new(7, 11, &mut s, &mut data).unwrap();
        let mut g = Context::new(&m, 1).unwrap();
        let vm = interpreter(&mut m);
        for duplicate_lease in [false, true] {
            let first = stage(&mut m, g.epoch, 1, Program::Transform);
            g.begin(&m, first, Program::Transform, PART, DONE).unwrap();
            let pb = if duplicate_lease { PUSH } else { PUSH + PAGE };
            let second = publish(&mut m, g.epoch, 2, vm, pb);
            if !duplicate_lease {
                // A valid QMD VA, but pointing at a different live slot.
                let at = addr(pb) + 9 * 4;
                m.commands[at..at + 4].copy_from_slice(&((QMD >> 8) as u32).to_le_bytes());
            }
            assert_eq!(g.begin(&m, second, vm, PART, DONE), Err(EPROTO));
            release(&mut m, 1);
            assert_eq!(g.finish(&m, first), Err(STALE));
            assert_eq!(g.pending, 1);
            g.reset(&m, g.epoch + 1).unwrap();
        }
    }

    #[test]
    fn invalid_image_slot_never_overwrites_a_launch() {
        let mut s = scratch();
        let mut data = vec![0u8; 8192];
        let (mut m, _, _) = Memory::new(7, 11, &mut s, &mut data).unwrap();
        let vm = interpreter(&mut m);
        stage(&mut m, 1, 1, vm);
        let old = m.commands.to_vec();
        let span = addr(PUSH)..addr(PUSH) + 48;
        for slot in [DEPTH as u32, u32::MAX] {
            assert_eq!(
                compute::stage(&mut m, span.clone(), PART, DONE, 2, Kind::Transform, slot),
                Err(INVALID)
            );
            assert_eq!(old.as_slice(), &*m.commands);
            assert!(matches!(
                compute::validate(&m, &m.commands[span.clone()], PART, DONE, 1, kind(vm), slot),
                Err(INVALID)
            ));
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
        let index = (QMD / PAGE) as usize + DEPTH - 1;
        let saved = std::mem::take(&mut m.space.test_page(4)[index]);
        assert!(g.reset(&m, 2).is_err());
        assert_eq!(g.epoch, 1);
        m.space.test_page(4)[index] = saved;
        g.reset(&m, 2).unwrap();
        assert_eq!(g.pending, 0);
        assert_eq!(g.push, [0; DEPTH]);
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
