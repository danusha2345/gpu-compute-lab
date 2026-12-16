// SPDX-License-Identifier: GPL-2.0-only
//! Mapped CPU backing for the channel model. Only USERD lives outside
//! the GPU virtual space. All data and control accesses walk the MMU.
use super::{DEPTH, EPROTO, Result, layout::Layout};
use crate::{
    nv_mmu::{
        Access::{ReadOnly, ReadWrite},
        Aperture::{self, Sys, Vram},
    },
    nv_space::{Mapping, Space},
    vram::{Arena, Handle, PAGE},
};

const QWORDS: usize = 512;
const PAGES: usize = 1 + DEPTH + 1 + 2 + 2;
pub(super) const DATA_WORDS: usize = (PAGES + 1) * QWORDS;
const _: () = assert!(PAGES == 14 && PAGE == QWORDS as u64 * 8);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    Ring,
    Push,
    Signal,
    Source,
    Target,
}
use Role::*;
const ROLES: [Role; 5] = [Ring, Push, Signal, Source, Target];
impl Role {
    fn spec(self, l: &Layout) -> (u64, usize, u64, Aperture) {
        match self {
            Ring => (l.ring, 0, 1, Sys),
            Push => (l.push, 1, DEPTH as u64, Sys),
            Signal => (l.sem, DEPTH + 1, 1, Sys),
            Source => (l.src, DEPTH + 2, 2, Vram),
            Target => (l.dst, DEPTH + 4, 2, Vram),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Run {
    pub(super) buffer: Handle,
    pub(super) map: Mapping,
    pub(super) pa: u64,
}

pub(super) struct Image<'a, 'b> {
    pub(super) space: &'a mut Space<'b>,
    pub(super) layout: Layout,
    pub(super) started: bool,
    pub(super) submitted: u64,
    pub(super) confirmed: u64,
    owner: u64,
    runs: [Option<Run>; 5],
    data: &'a mut [u64],
}
impl<'a, 'b> Image<'a, 'b> {
    pub(super) fn new(
        space: &'a mut Space<'b>,
        owner: u64,
        layout: Layout,
        data: &'a mut [u64],
    ) -> Result<Self> {
        let data = data.get_mut(..DATA_WORDS).ok_or(-90)?;
        data.fill(0);
        Ok(Self {
            space,
            owner,
            layout,
            data,
            runs: [None; 5],
            started: false,
            submitted: 0,
            confirmed: 0,
        })
    }
    pub(super) fn run(&self, r: Role) -> Result<Run> {
        self.runs[r as usize].ok_or(EPROTO)
    }

    fn allocate(&mut self, r: Role, local: &mut Arena<'_>, sys: &mut Arena<'_>) -> Result<()> {
        let (va, _, n, ap) = r.spec(&self.layout);
        let access = if matches!(r, Signal | Target) {
            ReadWrite
        } else {
            ReadOnly
        };
        let buffer = if ap == Vram {
            local.alloc(self.owner, n * PAGE, PAGE)?
        } else {
            sys.alloc(self.owner, n * PAGE, PAGE)?
        };
        let pa = if ap == Vram {
            local.resolve(self.owner, buffer)?
        } else {
            sys.resolve(self.owner, buffer)?
        }
        .start;
        let update = if ap == Vram {
            self.space.map(local, buffer, va, access)
        } else {
            self.space.map_sys(local, sys, buffer, va, access)
        };
        let change = match update {
            Ok(u) => u,
            Err(e) => {
                if ap == Vram {
                    local.free(self.owner, buffer)?
                } else {
                    sys.free(self.owner, buffer)?
                }
                return Err(e);
            }
        };
        if ap == Vram {
            self.space.complete(local, change, Ok(()))?
        } else {
            self.space.complete_sys(local, sys, change, Ok(()))?
        }
        self.runs[r as usize] = Some(Run {
            buffer,
            pa,
            map: change.mapping,
        });
        Ok(())
    }
    pub(super) fn bind(&mut self, local: &mut Arena<'_>, sys: &mut Arena<'_>) -> Result<()> {
        if self.runs.iter().any(Option::is_some) {
            return Err(-16);
        }
        for r in ROLES {
            if let Err(rc) = self.allocate(r, local, sys) {
                self.release(local, sys)?;
                return Err(rc);
            }
        }
        Ok(())
    }
    pub(super) fn release(&mut self, local: &mut Arena<'_>, sys: &mut Arena<'_>) -> Result<()> {
        if self.submitted != self.confirmed {
            return Err(-16);
        }
        // No CPU replay may run concurrently with this exclusive teardown.
        // Scrub all CPU backing before returning blocks for another owner.
        self.data.fill(0);
        core::hint::black_box(&*self.data);
        for r in ROLES.into_iter().rev() {
            if let Some(run) = self.runs[r as usize] {
                let change = self.space.unmap(run.map, self.confirmed)?;
                if r.spec(&self.layout).3 == Vram {
                    self.space.complete(local, change, Ok(()))?;
                    local.free(self.owner, run.buffer)?;
                } else {
                    self.space.complete_sys(local, sys, change, Ok(()))?;
                    sys.free(self.owner, run.buffer)?;
                }
                self.runs[r as usize] = None;
            }
        }
        self.space.close(local)
    }

    // Validate both fixed-size, non-overlapping staging destinations
    // before committing the group fence. Only infallible stores follow it.
    pub(super) fn stage_packet(
        &mut self,
        head: usize,
        entry: usize,
        packet: &[u32; super::DWORDS],
        gp: u64,
        fence: u64,
    ) -> Result<()> {
        if !head.is_multiple_of(2) {
            return Err(EPROTO);
        }
        let first = head / 2;
        let end = first.checked_add(super::DWORDS.div_ceil(2)).ok_or(EPROTO)?;
        let (words, gp_slot) = if entry < first {
            let (left, right) = self.data.split_at_mut_checked(first).ok_or(EPROTO)?;
            (
                right.get_mut(..end - first).ok_or(EPROTO)?,
                left.get_mut(entry).ok_or(EPROTO)?,
            )
        } else {
            let (left, right) = self.data.split_at_mut_checked(end).ok_or(EPROTO)?;
            (
                left.get_mut(first..).ok_or(EPROTO)?,
                right
                    .get_mut(entry.checked_sub(end).ok_or(EPROTO)?)
                    .ok_or(EPROTO)?,
            )
        };
        let [Some(r), Some(p), Some(f), Some(s), Some(d)] = self.runs else {
            return Err(EPROTO);
        };
        self.space
            .mark_batch(&[r.map, p.map, f.map, s.map, d.map], fence)?;
        for (dst, pair) in words.iter_mut().zip(packet.chunks(2)) {
            let (lo, hi) = match pair {
                [lo, hi] => (*lo, *hi),
                [lo] => (*lo, (u64::from_le(*dst) >> 32) as u32),
                _ => continue,
            };
            *dst = (u64::from(lo) | (u64::from(hi) << 32)).to_le();
        }
        *gp_slot = gp.to_le();
        self.submitted = fence;
        Ok(())
    }

    // Translate a dword to an offset in the CPU backing. The permutation
    // makes a linear access across two virtual pages observably wrong.
    pub(super) fn offset(&self, role: Role, va: u64, write: bool) -> Result<usize> {
        if va & 3 != 0 {
            return Err(EPROTO);
        }
        let entry = self.run(role)?;
        let (base, first, count, domain) = role.spec(&self.layout);
        let requested = if write { ReadWrite } else { ReadOnly };
        let pa = self.space.translate_in(entry.map, va, domain, requested)?;
        let delta = pa.checked_sub(entry.pa).ok_or(EPROTO)?;
        if delta >= count * PAGE || va.checked_sub(base) != Some(delta) {
            return Err(EPROTO);
        }
        let page = (first + (delta / PAGE) as usize) * 5 % PAGES;
        Ok((1 + page) * QWORDS * 2 + ((delta % PAGE) / 4) as usize)
    }
    pub(super) fn read(&self, index: usize) -> Result<u64> {
        self.data
            .get(index)
            .copied()
            .map(u64::from_le)
            .ok_or(EPROTO)
    }
    pub(super) fn write(&mut self, index: usize, v: u64) -> Result<()> {
        *self.data.get_mut(index).ok_or(EPROTO)? = v.to_le();
        Ok(())
    }
    pub(super) fn word(&self, index: usize) -> Result<u32> {
        Ok((self.read(index / 2)? >> ((index & 1) * 32)) as u32)
    }
    pub(super) fn put_word(&mut self, index: usize, value: u32) -> Result<()> {
        let shift = (index & 1) * 32;
        let kept = self.read(index / 2)? & !(0xffff_ffffu64 << shift);
        self.write(index / 2, kept | (u64::from(value) << shift))
    }
    pub(super) fn load(&self, r: Role, va: u64) -> Result<u32> {
        self.word(self.offset(r, va, false)?)
    }
    // Host writes are allowed to GPU-read-only staging and input pages.
    pub(super) fn seed(&mut self, r: Role, va: u64, value: u32) -> Result<()> {
        self.put_word(self.offset(r, va, false)?, value)
    }
}
