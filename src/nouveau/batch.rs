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
const FRAME: usize = STRIDE as usize * SLOTS;
const SRC: u64 = VIDEO + 8192 - SRC_BACK;
const DST: u64 = VIDEO + 24576 - DST_BACK;
const _: () = {
    assert!(PUSH_BYTES <= 4096 && PACKETS * 16 <= 4096);
    assert!(FRAME <= 4096 && OUTPUT + FRAME <= SIZE);
    assert!(BATCH < SLOTS && STRIDE >= LENGTH + 8 && STRIDE.is_multiple_of(4));
    assert!(SRC >= VIDEO && SRC + FRAME as u64 <= DST - 4);
    assert!(DST + FRAME as u64 <= VIDEO + SIZE as u64);
};

pub(super) struct Batch {
    upload: Vec<u32>,
    expected: [u32; FRAME / 4],
    tags: [u32; PACKETS],
    count: usize,
}

impl Batch {
    fn emit(&mut self, src: u64, dst: u64, bytes: u32, tag: u32) -> Result<()> {
        let marker = MARK + self.count * 16;
        let words = ce::packet(src, dst, HOST + marker as u64, bytes, tag)
            .ok_or("C7B5 packet outside diagnostic bounds")?;
        let offset = self.count * ce::DWORDS;
        self.upload[offset..offset + ce::DWORDS].copy_from_slice(&words);
        self.upload[marker / 4] = !tag;
        self.tags[self.count] = tag;
        self.count += 1;
        Ok(())
    }
    pub(super) fn new(wave: usize) -> Result<Self> {
        if wave >= WAVES {
            return Err("invalid wave".into());
        }
        let data = crate::transfer::Wave::new(wave);
        let mut b = Self {
            upload: vec![0; (OUTPUT + FRAME) / 4],
            expected: data.expected,
            tags: [0; PACKETS],
            count: 0,
        };
        b.upload[INPUT / 4..(INPUT + FRAME) / 4].copy_from_slice(&data.source);
        b.upload[SEED / 4..(SEED + FRAME) / 4].fill(GUARD);
        let tag = 0x5100_0000 | ((wave as u32) << 8);
        b.emit(HOST + INPUT as u64, SRC, FRAME as u32, tag)?;
        b.emit(HOST + SEED as u64, DST - 4, FRAME as u32, tag + 1)?;
        for (i, offset) in data.offsets.into_iter().enumerate() {
            let (_, seq) = transfer(wave, i);
            let off = offset as u32;
            b.emit(
                SRC + u64::from(off),
                DST + u64::from(off),
                LENGTH,
                seq as u32,
            )?;
        }
        b.emit(DST - 4, HOST + OUTPUT as u64, FRAME as u32, tag + 2)?;
        // No missing readback, even of a zero word, can validate by accident.
        for (dst, &want) in b.upload[OUTPUT / 4..].iter_mut().zip(&b.expected) {
            *dst = !want;
        }
        Ok(b)
    }
    pub(super) fn publish(&self, map: &mut Mapping) {
        map.upload(&self.upload);
    }
    pub(super) fn verify(&self, map: &Mapping) -> Result<()> {
        for (i, &tag) in self.tags.iter().enumerate() {
            let got = map.read(MARK / 4 + 4 * i);
            if got != tag {
                return Err(format!("C7B5 semaphore {i}: {got:#x} != {tag:#x}"));
            }
        }
        for (i, &want) in self.expected.iter().enumerate() {
            let got = map.read(OUTPUT / 4 + i);
            if got != want {
                return Err(format!("VRAM readback word {i}: {got:#x} != {want:#x}"));
            }
        }
        Ok(())
    }
}
pub(super) const CHECKED: usize = WAVES * FRAME;
