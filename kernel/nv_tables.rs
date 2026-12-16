// SPDX-License-Identifier: GPL-2.0-only
//! Mutable GA10x small-page tree. The caller holds an exclusive CPU image.
//! No CPU pointer is used as a physical address.
use super::{BAD, FULL, INVALID, Result};
use crate::nv_mmu::{self as mmu, Access, Aperture, Aperture::Vram, PAGE};

const WORDS: usize = 512;
const SPAN: u64 = PAGE * WORDS as u64;
const SHIFTS: [u32; 4] = [47, 38, 29, 21];
pub(super) const LIMIT: u64 = 1 << 37;
const SYS_LIMIT: u64 = 1 << 58;
pub(super) const STRIDE: usize = WORDS + 1;

// Metadata is separate from the contiguous hardware page images.
// Odd words identify the exact parent page and edge of each live node.
// Even words chain unused pages. Zero terminates the list. Page 0 is root.
pub(super) struct Tables<'a> {
    meta: &'a mut [u64],
    pages: &'a mut [[u64; WORDS]],
    base: u64,
    free: usize,
    first: usize,
}
fn edge(parent: usize, index: usize) -> u64 {
    ((parent as u64) << 10) | ((index as u64) << 1) | 1
}
fn path(va: u64) -> Result<([usize; 4], usize)> {
    let [a, b, c, d, e] = mmu::path(va).ok_or(INVALID)?;
    Ok(([a, b, c, d], e))
}
fn next(va: u64, end: u64) -> u64 {
    ((va | (SPAN - 1)) + 1).min(end)
}
impl<'a> Tables<'a> {
    pub(super) fn bytes(words: usize) -> Result<u64> {
        let n = words / STRIDE;
        if !words.is_multiple_of(STRIDE) || n < 5 || n as u64 > LIMIT / PAGE {
            return Err(INVALID);
        }
        Ok(n as u64 * PAGE)
    }
    pub(super) fn new(image: &'a mut [u64], base: u64) -> Result<Self> {
        let bytes = Self::bytes(image.len())?;
        if !base.is_multiple_of(PAGE) || base > LIMIT - bytes {
            return Err(INVALID);
        }
        let n = image.len() / STRIDE;
        let (meta, entries) = image.split_at_mut_checked(n).ok_or(INVALID)?;
        entries.fill(0);
        for (i, link) in meta.iter_mut().enumerate() {
            *link = if i == 0 {
                u64::MAX
            } else if i + 1 == n {
                0
            } else {
                ((i + 1) as u64) << 1
            };
        }
        Ok(Self {
            meta,
            pages: entries.as_chunks_mut::<WORDS>().0,
            base,
            free: n - 1,
            first: 1,
        })
    }
    pub(super) fn used(&self) -> usize {
        self.pages.len() - self.free
    }
    fn read(&self, page: usize, index: usize) -> Result<u64> {
        self.pages
            .get(page)
            .and_then(|p| p.get(index))
            .copied()
            .map(u64::from_le)
            .ok_or(BAD)
    }
    fn write(&mut self, page: usize, index: usize, value: u64) -> Result<()> {
        *self
            .pages
            .get_mut(page)
            .and_then(|p| p.get_mut(index))
            .ok_or(BAD)? = value.to_le();
        Ok(())
    }
    fn child(&self, page: usize, index: usize, dual: bool) -> Result<Option<usize>> {
        if dual && self.read(page, index.checked_sub(1).ok_or(BAD)?)? != 0 {
            return Err(BAD);
        }
        let raw = self.read(page, index)?;
        if raw == 0 {
            return Ok(None);
        }
        let Some((pa, Vram)) = mmu::decode_pde(raw) else {
            return Err(BAD);
        };
        let id = (pa.checked_sub(self.base).ok_or(BAD)? / PAGE) as usize;
        if id == 0 || self.meta.get(id).copied() != Some(edge(page, index)) {
            return Err(BAD);
        }
        Ok(Some(id))
    }
    fn attach(&mut self, page: usize, index: usize) -> Result<usize> {
        let id = self.first;
        let old = *self.meta.get(id).ok_or(BAD)?;
        if id == 0 || self.free == 0 || old & 1 != 0 {
            return Err(BAD);
        }
        let raw = mmu::pde(self.base + id as u64 * PAGE, Vram).ok_or(BAD)?;
        self.first = (old >> 1) as usize;
        self.free -= 1;
        *self.meta.get_mut(id).ok_or(BAD)? = edge(page, index);
        self.write(page, index, raw)?;
        Ok(id)
    }
    // Only after the invalidation barrier can another update reuse a node.
    fn prune(&mut self, mut page: usize) -> Result<()> {
        while page != 0 {
            if self.pages.get(page).ok_or(BAD)?.iter().any(|&w| w != 0) {
                break;
            }
            let tag = *self.meta.get(page).ok_or(BAD)?;
            let parent = (tag >> 10) as usize;
            let index = ((tag >> 1) & 511) as usize;
            if self.child(parent, index, false)? != Some(page) {
                return Err(BAD);
            }
            self.write(parent, index, 0)?;
            *self.meta.get_mut(page).ok_or(BAD)? = (self.first as u64) << 1;
            self.first = page;
            self.free += 1;
            page = parent;
        }
        Ok(())
    }

    // Validate the entire update before the first store. Count each missing
    // prefix once, including prefixes shared by several absent leaf pages.
    pub(super) fn check(
        &self,
        start: u64,
        end: u64,
        pa: u64,
        domain: Aperture,
        access: Access,
        remove: bool,
    ) -> Result<()> {
        // Only leaf PTEs may address SYS. All directory pages and the
        // root remain in the same 37-bit VRAM run.
        let limit = match domain {
            Vram => LIMIT,
            Aperture::Sys => SYS_LIMIT,
        };
        if start >= end
            || end > 1 << 49
            || !(start | end | pa).is_multiple_of(PAGE)
            || pa >= limit
            || end - start > limit - pa
        {
            return Err(INVALID);
        }
        if (end - start) > ((self.pages.len() - 4) as u64) * SPAN {
            return Err(FULL);
        }
        let mut missing = 0usize;
        let mut va = start;
        while va < end {
            let stop = next(va, end);
            let (indices, leaf) = path(va)?;
            let mut page = Some(0);
            for (index, shift) in indices.into_iter().zip(SHIFTS) {
                if let Some(parent) = page {
                    page = self.child(parent, index, shift == 21)?;
                }
                if page.is_none() {
                    if remove {
                        return Err(BAD);
                    }
                    if va == start || va.is_multiple_of(1u64 << shift) {
                        missing += 1;
                        if missing > self.free {
                            return Err(FULL);
                        }
                    }
                }
            }
            if let Some(page) = page {
                let count = ((stop - va) / PAGE) as usize;
                let entries = self
                    .pages
                    .get(page)
                    .and_then(|p| p.get(leaf..leaf + count))
                    .ok_or(BAD)?;
                for (i, &w) in entries.iter().enumerate() {
                    let want = if remove {
                        mmu::pte(pa + (va - start) + i as u64 * PAGE, domain, access, false)
                            .ok_or(BAD)?
                    } else {
                        0
                    };
                    if u64::from_le(w) != want {
                        return Err(BAD);
                    }
                }
            }
            va = stop;
        }
        Ok(())
    }
    // Exclusive ownership after successful check(). One walk per 2 MiB span.
    pub(super) fn apply(
        &mut self,
        start: u64,
        end: u64,
        pa: u64,
        domain: Aperture,
        access: Access,
        remove: bool,
    ) -> Result<()> {
        let mut va = start;
        while va < end {
            let stop = next(va, end);
            let (indices, leaf) = path(va)?;
            let mut page = 0;
            for (index, shift) in indices.into_iter().zip(SHIFTS) {
                page = match self.child(page, index, shift == 21)? {
                    Some(child) => child,
                    None if !remove => self.attach(page, index)?,
                    None => return Err(BAD),
                };
            }
            let count = ((stop - va) / PAGE) as usize;
            let entries = self
                .pages
                .get_mut(page)
                .and_then(|p| p.get_mut(leaf..leaf + count))
                .ok_or(BAD)?;
            if remove {
                entries.fill(0);
                self.prune(page)?;
            } else {
                for (i, w) in entries.iter_mut().enumerate() {
                    *w = mmu::pte(pa + (va - start) + i as u64 * PAGE, domain, access, false)
                        .ok_or(BAD)?
                        .to_le();
                }
            }
            va = stop;
        }
        Ok(())
    }
    pub(super) fn walk(&self, va: u64) -> Result<(u64, Aperture, Access)> {
        let (indices, leaf) = path(va)?;
        let mut page = 0;
        for (index, shift) in indices.into_iter().zip(SHIFTS) {
            page = self.child(page, index, shift == 21)?.ok_or(BAD)?;
        }
        let Some((pa, domain, access, false)) = mmu::decode_pte(self.read(page, leaf)?) else {
            return Err(BAD);
        };
        Ok((pa + (va & (PAGE - 1)), domain, access))
    }
    pub(super) fn empty(&self) -> bool {
        self.used() == 1
            && self
                .pages
                .first()
                .is_some_and(|root| root.iter().all(|&w| w == 0))
    }
    #[cfg(test)]
    pub(super) fn page_mut(&mut self, id: usize) -> &mut [u64; WORDS] {
        &mut self.pages[id]
    }
    #[cfg(test)]
    pub(super) fn snapshot(&self) -> Vec<u64> {
        self.meta
            .iter()
            .chain(self.pages.iter().flatten())
            .copied()
            .collect()
    }
}
