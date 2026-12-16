// SPDX-License-Identifier: GPL-2.0-only
//! Straight-line u32 register programs. The driver owns all addressing,
//! iteration, launch state and bounds. Only data instructions cross the ABI.
use super::*;

pub(super) const MAX: usize = 256 * 8;
pub(super) const REGISTERS: u32 = 23;

// Zero is the empty state in vzalloc'd Scratch. No temporary program on the
// kernel stack. A serial is never recycled, even across queue recovery.
pub(super) struct Entry {
    id: u64,
    len: usize,
    bytes: [u8; MAX],
}
pub(super) struct Store<'a> {
    entries: &'a mut [Entry],
    serial: u32,
}
impl<'a> Store<'a> {
    pub fn new(entries: &'a mut [Entry]) -> Self {
        for e in entries.iter_mut() {
            e.clear();
        }
        Self { entries, serial: 0 }
    }
    pub fn load(&mut self, owner: u64, bytes: &[u8]) -> Result<u64> {
        verify(bytes)?;
        let next = self
            .serial
            .checked_add(1)
            .filter(|v| *v <= (1u32 << 31))
            .ok_or(EOVERFLOW)?;
        let e = self.entries.iter_mut().find(|e| e.id == 0).ok_or(ENOSPC)?;
        e.bytes
            .get_mut(..bytes.len())
            .ok_or(INVALID)?
            .copy_from_slice(bytes);
        e.len = bytes.len();
        // Upper half of the per-session handle namespace is for programs.
        e.id = (owner << 32) | u64::from(u32::MAX - next + 1);
        self.serial = next;
        Ok(e.id)
    }
    pub fn get(&self, id: u64) -> Result<&[u8]> {
        let e = self
            .entries
            .iter()
            .find(|e| id != 0 && e.id == id)
            .ok_or(STALE)?;
        e.bytes.get(..e.len).ok_or(EPROTO)
    }
    fn unload(&mut self, id: u64) -> Result<()> {
        let e = self
            .entries
            .iter_mut()
            .find(|e| id != 0 && e.id == id)
            .ok_or(STALE)?;
        e.clear();
        Ok(())
    }
}
impl Entry {
    fn clear(&mut self) {
        self.id = 0;
        self.len = 0;
        self.bytes.fill(0);
    }
}

impl App<'_> {
    pub(super) fn unload(&mut self, id: u64) -> Result<()> {
        if self
            .jobs
            .iter()
            .flatten()
            .any(|j| matches!(j, Job::Buffer(b) if b.kind == Kind::Program(id)))
        {
            return Err(BUSY);
        }
        self.mem.programs.unload(id)
    }
}
pub(super) fn verify(code: &[u8]) -> Result<()> {
    let (ops, tail) = code.as_chunks::<8>();
    if ops.is_empty() || !tail.is_empty() || code.len() > MAX {
        return Err(INVALID);
    }
    for (i, &[op, dst, a, b, x, y, z, w]) in ops.iter().enumerate() {
        if (dst | a | b) >= 8 || (op == 0) != (i + 1 == ops.len()) {
            return Err(INVALID);
        }
        match op {
            0 if dst | b | x | y | z | w == 0 => (),
            1 if a | b == 0 => (),
            2..=12 if x | y | z | w == 0 => (),
            _ => return Err(INVALID),
        }
    }
    Ok(())
}

// The mapped image is compared to the immutable, verified upload before
// entering the lane loop. All arithmetic wraps at 32 bits.
#[inline(never)]
pub(super) fn run(code: &[u8], x: u32, index: u32) -> Result<u32> {
    let mut regs = [x, index, 0, 0, 0, 0, 0, 0];
    for &[op, dst, left, right, i, j, k, l] in code.as_chunks::<8>().0 {
        let a = *regs.get(left as usize).ok_or(EPROTO)?;
        let b = *regs.get(right as usize).ok_or(EPROTO)?;
        let out = regs.get_mut(dst as usize).ok_or(EPROTO)?;
        *out = match op {
            0 => return Ok(a),
            1 => u32::from_le_bytes([i, j, k, l]),
            2 => a.wrapping_add(b),
            3 => a.wrapping_sub(b),
            4 => a.wrapping_mul(b),
            5 => a ^ b,
            6 => a & b,
            7 => a | b,
            8 => a.wrapping_shl(b),
            9 => a.wrapping_shr(b),
            10 => a.rotate_right(b),
            11 => u32::from(a < b),
            12 => {
                if *out != 0 {
                    a
                } else {
                    b
                }
            }
            _ => return Err(EPROTO),
        };
    }
    Err(EPROTO)
}
