//! A fixed, bounded diagnostic using only two private 64 KiB GPU mappings.
use super::{Result, ce, io::Mapping, plan::*};

pub(super) const HOST: u64 = 1 << 32;
pub(super) const VIDEO: u64 = 2 << 32;
pub(super) const SIZE: usize = 65536;
pub(super) const PACKETS: usize = BATCH + 3;
pub(super) const PUSH_BYTES: u32 = (PACKETS * ce::DWORDS * 4) as u32;
const MARK: usize = 4096;
const INPUT: usize = 8192;
const SEED: usize = 12288;
const OUTPUT: usize = 16384;
pub(super) const FRAME: usize = STRIDE as usize * SLOTS;
// Three disjoint CPU-owned slots. Nouveau controls its own hardware ring.
const SLOT_BYTES: usize = OUTPUT + 4096;
pub(super) const PUSH_SLOTS: usize = SIZE / SLOT_BYTES;
pub(super) const STRESS_WAVES: usize = 256;
const SRC: u64 = VIDEO + 8192 - SRC_BACK;
const DST: u64 = VIDEO + 24576 - DST_BACK;
const _: () = {
    assert!(PUSH_BYTES <= 4096 && PACKETS * 16 <= 4096);
    assert!(FRAME <= 4096 && OUTPUT + FRAME <= SIZE);
    assert!(PUSH_SLOTS >= 2 && STRESS_WAVES <= 256);
    assert!(BATCH < SLOTS && STRIDE >= LENGTH + 8 && STRIDE.is_multiple_of(4));
    assert!(SRC >= VIDEO && SRC + FRAME as u64 <= DST - 4);
    assert!(DST + FRAME as u64 <= VIDEO + SIZE as u64);
};

pub(super) struct Batch {
    base: usize,
    upload: Vec<u32>,
    expected: [u32; FRAME / 4],
    tags: [u32; PACKETS],
    count: usize,
}

impl Batch {
    fn emit(&mut self, src: u64, dst: u64, bytes: u32, tag: u32) -> Result<()> {
        let marker = MARK + self.count * 16;
        let words = ce::packet(src, dst, self.push_va() + marker as u64, bytes, tag)
            .ok_or("C7B5 packet outside diagnostic bounds")?;
        let offset = self.count * ce::DWORDS;
        self.upload[offset..offset + ce::DWORDS].copy_from_slice(&words);
        self.upload[marker / 4] = !tag;
        self.tags[self.count] = tag;
        self.count += 1;
        Ok(())
    }
    pub(super) fn new(wave: usize, rotate: bool) -> Result<Self> {
        if wave >= if rotate { STRESS_WAVES } else { WAVES } {
            return Err("invalid wave".into());
        }
        let mut b = Self {
            base: if rotate {
                wave % PUSH_SLOTS * SLOT_BYTES
            } else {
                0
            },
            upload: vec![0; (OUTPUT + FRAME) / 4],
            expected: [GUARD; FRAME / 4],
            tags: [0; PACKETS],
            count: 0,
        };
        b.upload[SEED / 4..(SEED + FRAME) / 4].fill(GUARD);
        let tag = 0x5100_0000 | ((wave as u32) << 8);
        let host = b.push_va();
        b.emit(host + INPUT as u64, SRC, FRAME as u32, tag)?;
        b.emit(host + SEED as u64, DST - 4, FRAME as u32, tag + 1)?;
        // Advance the full sequence across all waves, including u32 rollover.
        // The destination starts one word after the leading guard.
        for i in 0..BATCH {
            let (slot, seq) = transfer(wave, i);
            let off = slot * STRIDE;
            for word in 0..LENGTH / 4 {
                let j = (off / 4 + word) as usize;
                let v = value(seq, word);
                b.upload[INPUT / 4 + j] = v;
                b.expected[j + 1] = v;
            }
            b.emit(
                SRC + u64::from(off),
                DST + u64::from(off),
                LENGTH,
                seq as u32,
            )?;
        }
        b.emit(DST - 4, host + OUTPUT as u64, FRAME as u32, tag + 2)?;
        // No missing readback, even of a zero word, can validate by accident.
        for (dst, &want) in b.upload[OUTPUT / 4..].iter_mut().zip(&b.expected) {
            *dst = !want;
        }
        Ok(b)
    }
    pub(super) fn push_va(&self) -> u64 {
        HOST + self.base as u64
    }
    pub(super) fn publish(&self, map: &mut Mapping) {
        map.upload(self.base / 4, &self.upload);
    }
    pub(super) fn verify(&self, map: &Mapping) -> Result<()> {
        for (i, &tag) in self.tags.iter().enumerate() {
            let got = map.read((self.base + MARK) / 4 + 4 * i);
            if got != tag {
                return Err(format!("C7B5 semaphore {i}: {got:#x} != {tag:#x}"));
            }
        }
        for (i, &want) in self.expected.iter().enumerate() {
            let got = map.read((self.base + OUTPUT) / 4 + i);
            if got != want {
                return Err(format!("VRAM readback word {i}: {got:#x} != {want:#x}"));
            }
        }
        Ok(())
    }
    // Also catch writes to old slots, padding, inputs or the push itself.
    // The shadow is initialized once and never learned from a GPU response.
    pub(super) fn audit(&self, map: &Mapping, shadow: &mut [u32]) -> Result<()> {
        let first = self.base / 4;
        let slot = &mut shadow[first..first + self.upload.len()];
        slot.copy_from_slice(&self.upload);
        for (i, &tag) in self.tags.iter().enumerate() {
            slot[MARK / 4 + 4 * i] = tag;
        }
        slot[OUTPUT / 4..].copy_from_slice(&self.expected);
        for (i, &want) in shadow.iter().enumerate() {
            let got = map.read(i);
            if got != want {
                return Err(format!("GART word {i}: {got:#x} != {want:#x}"));
            }
        }
        Ok(())
    }
}
pub(super) const CHECKED: usize = WAVES * FRAME;
