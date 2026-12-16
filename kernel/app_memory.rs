// SPDX-License-Identifier: GPL-2.0-only
//! One offline address space per open file. No DMA, client VA or physical
//! addresses cross the ABI. The arenas index only this file's CPU backing.
use super::*;
use crate::nv_space::Binding;
use core::mem::MaybeUninit;

const MAX_BUFFERS: usize = 16;
const CONTROL_PAGES: usize = DEPTH + 2 + 4 * DEPTH;
const HEAP: u64 = 1 << 21;
const PA: u64 = 1 << 28;
const SYS_PA: u64 = 1 << 48;
pub(super) const RING: u64 = PAGE;
pub(super) const PUSH: u64 = RING + PAGE;
pub(super) const SEM: u64 = PUSH + DEPTH as u64 * PAGE;
pub(super) const CODE: u64 = SEM + PAGE;
pub(super) const CB: u64 = CODE + PAGE;
pub(super) const BYTECODE: u64 = CB + PAGE;
pub(super) const QMD: u64 = CODE + 3 * DEPTH as u64 * PAGE;
// A live GPFIFO slot is the lease for all four pages until retirement.
// The three immutable launch pages and the writable QMD are separate runs.
pub(super) fn image(slot: u32) -> Result<[u64; 4]> {
    if slot >= DEPTH as u32 {
        return Err(INVALID);
    }
    let offset = u64::from(slot) * PAGE;
    Ok([
        CODE + 3 * offset,
        CB + 3 * offset,
        BYTECODE + 3 * offset,
        QMD + offset,
    ])
}
// Four upper levels plus one SYS and four data leaves (8 MiB).
const TABLES: usize = 9;
pub(super) const LIMIT: u64 = (TABLES as u64 - 5) * HEAP;
const _: () = assert!(QMD + DEPTH as u64 * PAGE <= HEAP);

// Zero is valid for slots and words. Initialize the potentially
// niche-bearing Option<T> entries before creating the typed slices.
pub(super) struct Scratch {
    control: MaybeUninit<[Mapping; 3]>,
    program: MaybeUninit<[Mapping; 2]>,
    allocations: MaybeUninit<[Handle; 5]>,
    queue: MaybeUninit<NvRing>,
    slots: [Slot; 2 * MAX_BUFFERS + 2],
    sys_slots: [Slot; 6],
    bindings: [MaybeUninit<Option<Binding>>; MAX_BUFFERS + 5],
    buffers: [MaybeUninit<Option<Buffer>>; MAX_BUFFERS],
    programs: [program::Entry; DEPTH],
    jobs: [MaybeUninit<Option<Job>>; DEPTH],
    flights: [MaybeUninit<Option<pipeline::Flight>>; DEPTH],
    tables: [u64; TABLES * TABLE_WORDS],
    controls: [u8; CONTROL_PAGES * PAGE as usize],
}
// Keep large one-time initializers separate so the freestanding backend
// can use direct calls to Linux memcpy rather than retaining a GOT entry.
#[inline(never)]
fn install<T>(slot: &mut MaybeUninit<T>, value: T) -> &T {
    slot.write(value)
}
fn empty<T>(raw: &mut [MaybeUninit<Option<T>>]) -> &mut [Option<T>] {
    for item in raw.iter_mut() {
        item.write(None);
    }
    // SAFETY: every item has just been written, and the slice is exclusive.
    unsafe { raw.assume_init_mut() }
}
#[derive(Clone, Copy)]
pub(super) struct Buffer {
    pub id: u64,
    allocation: Handle,
    pub map: Mapping,
    va: u64,
    len: u64,
}
impl Buffer {
    pub fn addr(self, offset: u64, bytes: u64) -> Result<u64> {
        if offset > self.len || bytes > self.len - offset {
            return Err(INVALID);
        }
        Ok(self.va + offset)
    }
}
pub(super) struct Memory<'a> {
    pub owner: u64,
    serial: u32,
    local: Arena<'a>,
    sys: Arena<'a>,
    pub space: Space<'a>,
    pub control: &'a [Mapping; 3],
    pub program: &'a [Mapping; 2],
    allocations: &'a [Handle; 5],
    buffers: &'a mut [Option<Buffer>],
    pub flights: &'a mut [Option<pipeline::Flight>],
    pub programs: program::Store<'a>,
    pub commands: &'a mut [u8],
    pub data: &'a mut [u8],
}

impl<'a> Memory<'a> {
    #[inline(never)]
    pub fn new(
        device: u64,
        owner: u64,
        raw: &'a mut Scratch,
        data: &'a mut [u8],
    ) -> Result<(Self, &'a mut [Option<Job>], &'a mut NvRing)> {
        let size = data.len() as u64;
        if size == 0 || size > LIMIT || !size.is_multiple_of(PAGE) || owner > u32::MAX as u64 {
            return Err(INVALID);
        }
        let mut local = Arena::new(
            device,
            owner,
            &[Range {
                start: PA - TABLES as u64 * PAGE,
                end: PA + size,
            }],
            &[],
            &mut raw.slots,
        )?;
        let mut space = Space::new(&mut local, owner, &mut raw.tables, empty(&mut raw.bindings))?;
        let mut sys = Arena::new(
            if device == 1 { 2 } else { 1 },
            owner,
            &[Range {
                start: SYS_PA,
                end: SYS_PA + raw.controls.len() as u64,
            }],
            &[],
            &mut raw.sys_slots,
        )?;
        // Each failed admission discards the entire still-private image.
        let mut bind = |va, pages, access| -> Result<(Mapping, Handle)> {
            let h = sys.alloc(owner, pages * PAGE, PAGE)?;
            let update = space.map_sys(&local, &mut sys, h, va, access)?;
            space.complete_sys(&local, &mut sys, update, Ok(()))?;
            Ok((update.mapping, h))
        };
        let (r, rh) = bind(RING, 1u64, Access::ReadOnly)?;
        let queue = raw.queue.write(NvRing::new(PUSH, DEPTH as u32)?);
        queue.mapping = Some(r);
        let (p, ph) = bind(PUSH, DEPTH as u64, Access::ReadOnly)?;
        let (s, sh) = bind(SEM, 1u64, Access::ReadWrite)?;
        let (code, ch) = bind(CODE, 3 * DEPTH as u64, Access::ReadOnly)?;
        let (qmd, qh) = bind(QMD, DEPTH as u64, Access::ReadWrite)?;
        raw.controls.fill(0);
        Ok((
            Self {
                owner,
                serial: 0,
                local,
                sys,
                space,
                control: install(&mut raw.control, [r, p, s]),
                program: raw.program.write([code, qmd]),
                allocations: install(&mut raw.allocations, [rh, ph, sh, ch, qh]),
                buffers: empty(&mut raw.buffers),
                flights: empty(&mut raw.flights),
                programs: program::Store::new(&mut raw.programs),
                commands: &mut raw.controls,
                data,
            },
            empty(&mut raw.jobs),
            queue,
        ))
    }

    pub fn get(&self, id: u64) -> Result<Buffer> {
        self.buffers
            .iter()
            .flatten()
            .find(|b| b.id == id)
            .copied()
            .ok_or(STALE)
    }
    pub fn allocate(&mut self, len: u64) -> Result<u64> {
        if len == 0 || len > self.data.len() as u64 {
            return Err(INVALID);
        }
        let slot = self
            .buffers
            .iter_mut()
            .find(|b| b.is_none())
            .ok_or(ENOSPC)?;
        let serial = self
            .serial
            .checked_add(1)
            .filter(|v| *v <= i32::MAX as u32)
            .ok_or(EOVERFLOW)?;
        let allocation = self.local.alloc(self.owner, len, PAGE)?;
        let run = self.local.resolve(self.owner, allocation)?;
        let va = HEAP + (run.start - PA);
        let update = match self
            .space
            .map(&mut self.local, allocation, va, Access::ReadWrite)
        {
            Ok(u) => u,
            Err(e) => {
                self.local.free(self.owner, allocation)?;
                return Err(e);
            }
        };
        self.space.complete(&mut self.local, update, Ok(()))?;
        self.serial = serial;
        let id = (self.owner << 32) | u64::from(serial);
        *slot = Some(Buffer {
            id,
            allocation,
            map: update.mapping,
            va,
            len,
        });
        Ok(id)
    }
    pub fn release(&mut self, id: u64, done: u64) -> Result<()> {
        let slot = self
            .buffers
            .iter_mut()
            .find(|s| s.is_some_and(|b| b.id == id))
            .ok_or(STALE)?;
        let b = slot.ok_or(STALE)?;
        let run = self.local.resolve(self.owner, b.allocation)?;
        let region = self
            .data
            .get_mut((run.start - PA) as usize..(run.end - PA) as usize)
            .ok_or(EPROTO)?;
        let change = self.space.unmap(b.map, done)?;
        self.space.complete(&mut self.local, change, Ok(()))?;
        region.fill(0);
        core::hint::black_box(&*region);
        self.local.free(self.owner, b.allocation)?;
        *slot = None;
        Ok(())
    }
    // Check the full walk before publishing or exposing bytes. Space checks
    // exact PA, rights and aperture. Each buffer is a single run here.
    pub fn span(
        &self,
        map: Mapping,
        va: u64,
        len: u64,
        access: Access,
    ) -> Result<core::ops::Range<usize>> {
        let offset = va.checked_sub(HEAP).ok_or(INVALID)?;
        let end = offset
            .checked_add(len)
            .filter(|&e| e <= self.data.len() as u64)
            .ok_or(INVALID)?;
        let mut at = offset;
        while at < end {
            if self.space.translate(map, HEAP + at, access)? != PA + at {
                return Err(EPROTO);
            }
            at = (at | (PAGE - 1)) + 1;
        }
        Ok(offset as usize..end as usize)
    }
    pub fn ctrl(
        &self,
        map: Mapping,
        va: u64,
        bytes: usize,
        access: Access,
    ) -> Result<core::ops::Range<usize>> {
        if bytes == 0 || bytes as u64 > PAGE - va % PAGE {
            return Err(EPROTO);
        }
        let pa = self.space.translate_in(map, va, Aperture::Sys, access)?;
        let at = pa.checked_sub(SYS_PA).ok_or(EPROTO)?;
        if at != va.checked_sub(RING).ok_or(EPROTO)?
            || at + bytes as u64 > self.commands.len() as u64
        {
            return Err(EPROTO);
        }
        Ok(at as usize..at as usize + bytes)
    }
    // A reset is not authority to repair corrupt translations. Check every
    // live data run and control page before allowing the channel to reopen.
    pub fn validate(&self) -> Result<()> {
        for b in self.buffers.iter().flatten() {
            self.local.resolve(self.owner, b.allocation)?;
            self.span(b.map, b.va, b.len, Access::ReadWrite)?;
        }
        let [r, p, s] = *self.control;
        let [code, qmd] = *self.program;
        for (map, va, access) in [(r, RING, Access::ReadOnly), (s, SEM, Access::ReadWrite)] {
            self.ctrl(map, va, PAGE as usize, access)?;
        }
        for i in 0..DEPTH {
            self.ctrl(p, PUSH + i as u64 * PAGE, PAGE as usize, Access::ReadOnly)?;
            let [isa, cb, ops, desc] = image(i as u32)?;
            for va in [isa, cb, ops] {
                self.ctrl(code, va, PAGE as usize, Access::ReadOnly)?;
            }
            self.ctrl(qmd, desc, PAGE as usize, Access::ReadWrite)?;
        }
        Ok(())
    }

    // Called only after the executor is quiescent, including cancellation.
    pub fn close(&mut self, last: u64) -> Result<()> {
        while let Some(id) = self.buffers.iter().flatten().next().map(|b| b.id) {
            self.release(id, last)?;
        }
        self.commands.fill(0);
        for (map, h) in self
            .control
            .iter()
            .chain(self.program)
            .copied()
            .zip(self.allocations.iter().copied())
        {
            let u = self.space.unmap(map, last)?;
            self.space
                .complete_sys(&self.local, &mut self.sys, u, Ok(()))?;
            self.sys.free(self.owner, h)?;
        }
        self.space.close(&mut self.local)?;
        if self.local.free_bytes() != self.data.len() as u64 + TABLES as u64 * PAGE
            || self.sys.free_bytes() != self.commands.len() as u64
        {
            return Err(EPROTO);
        }
        Ok(())
    }
}
