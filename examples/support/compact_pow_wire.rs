//! Bounded per-lane lists (up to three sorted 7-bit offsets) and
//! exact mask retry. Every packet identifies its job, range and pass.
use super::{Result, mining};
use sha2::{Digest, Sha256};

pub(super) const WORDS: usize = 260;
const LANES: usize = WORDS - 4;
pub(super) const CHUNK: usize = LANES * 128;
pub(super) type Target = [u8; 32];

#[derive(Clone, Copy)]
pub(super) struct Job {
    pub header: [u8; 76],
    pub target: Target,
    pub base: u32,
    pub count: usize,
}

impl Job {
    pub fn check(self) -> Result<()> {
        if !(1..=16 * CHUNK).contains(&self.count)
            || self.base.checked_add(self.count as u32 - 1).is_none()
        {
            return Err("empty, excessive or wrapping SHA range".into());
        }
        Ok(())
    }

    pub fn table(self, id: u32) -> Result<[u32; 256]> {
        self.check()?;
        // Only the SHA midstate and the remaining three words are shared
        // with the prefix experiment. All eight target limbs replace its ABI.
        let mut table = mining::job(&self.header, 1, false);
        for (i, bytes) in self.target.as_chunks::<4>().0.iter().enumerate() {
            table[11 + i] = u32::from_be_bytes(*bytes);
        }
        table[19] = self.base;
        table[20] = self.count as u32;
        table[21] = id;
        Ok(table)
    }

    pub fn hash(self, nonce: u32) -> Target {
        let mut block = [0u8; 80];
        block[..76].copy_from_slice(&self.header);
        block[76..].copy_from_slice(&nonce.to_le_bytes());
        let mut digest: Target = Sha256::digest(Sha256::digest(block)).into();
        digest.reverse();
        digest
    }

    pub fn expected(self, ranges: usize) -> Result<Vec<Vec<u32>>> {
        self.check()?;
        (0..ranges)
            .map(|index| {
                let portion = self.portion(index, 0)?;
                Ok((0..portion.count)
                    .map(|i| portion.base + i)
                    .filter(|&nonce| self.hash(nonce) <= self.target)
                    .collect())
            })
            .collect()
    }

    pub fn portion(self, index: usize, id: u32) -> Result<Portion> {
        self.check()?;
        if index >= self.count.div_ceil(CHUNK) {
            return Err("bad portion index".into());
        }
        let offset = index * CHUNK;
        Ok(Portion {
            id,
            offset: offset as u32,
            base: self.base + offset as u32,
            count: (self.count - offset).min(CHUNK) as u32,
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Portion {
    id: u32,
    offset: u32,
    base: u32,
    count: u32,
}

impl Portion {
    pub fn inputs(self, compact: bool) -> Vec<Vec<u32>> {
        let passes = if compact { 0..=0 } else { 1..=4 };
        passes
            .map(|pass| vec![self.offset | (pass << 28); WORDS])
            .collect()
    }

    fn check(self, packet: &[u32], pass: u32) -> Result<()> {
        if packet.len() != WORDS || packet[..4] != [self.id, self.base, self.count, pass] {
            return Err("wrong generation, base, count or SHA pass".into());
        }
        Ok(())
    }

    // No incomplete candidate list escapes on overflow. Verify the count
    // and stored prefix against the CPU even for lanes that will be retried.
    pub fn compact(self, packet: &[u32], expected: &[u32]) -> Result<Option<Vec<u32>>> {
        self.check(packet, 0)?;
        let mut hits = Vec::new();
        let mut seen = 0;
        let mut overflow = false;
        for (i, &word) in packet[4..].iter().enumerate() {
            let start = i as u32 * 128;
            let active = self.count.saturating_sub(start).min(128);
            let count = ((word >> 21) & 255) as usize;
            let take = count.min(3);
            let flag = word >> 31 != 0;
            if word & 0x6000_0000 != 0
                || count > active as usize
                || flag != (count > 3)
                || (word & 0x1f_ffff) >> (take * 7) != 0
            {
                return Err(format!("bad list word {i}"));
            }
            let reference = expected.get(seen..seen + count).ok_or("excess SHA count")?;
            let mut prev = None;
            for (slot, &nonce) in reference.iter().enumerate() {
                let local = nonce
                    .checked_sub(self.base)
                    .and_then(|j| j.checked_sub(start))
                    .ok_or("wrong list count")?;
                if local >= active || prev.is_some_and(|p| local <= p) {
                    return Err("bad SHA lane".into());
                }
                if slot < take {
                    let delta = (word >> (slot * 7)) & 127;
                    if local != delta {
                        return Err("wrong compact hit".into());
                    }
                    hits.push(self.base + start + delta);
                }
                prev = Some(local);
            }
            seen += count;
            overflow |= flag;
        }
        if seen != expected.len() {
            return Err("missing list hits".into());
        }
        Ok((!overflow).then_some(hits))
    }

    pub fn masks(self, packets: &[Vec<u32>]) -> Result<Vec<u32>> {
        if packets.len() != 4 {
            return Err("expected four SHA planes".into());
        }
        for (i, p) in packets.iter().enumerate() {
            self.check(p, i as u32 + 1)?;
        }
        let mut hits = Vec::new();
        for lane in 0..LANES {
            for (plane, packet) in packets.iter().enumerate() {
                let mut mask = packet[lane + 4];
                while mask != 0 {
                    let j = (lane * 128 + plane * 32) as u32 + mask.trailing_zeros();
                    if j >= self.count {
                        return Err("bit beyond SHA tail".into());
                    }
                    hits.push(self.base + j);
                    mask &= mask - 1;
                }
            }
        }
        Ok(hits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job() -> Job {
        Job {
            header: mining::template(),
            target: [255; 32],
            base: u32::MAX - 128,
            count: 129,
        }
    }

    #[test]
    fn exact_tail_and_invalid_geometry() {
        let mut j = job();
        assert!(j.table(1).is_ok());
        assert!(j.portion(usize::MAX, 1).is_err());
        for count in [0, 130, usize::MAX] {
            j.count = count;
            assert!(j.table(1).is_err());
        }
    }

    #[test]
    fn missing_duplicate_reserved_and_excess_are_errors() {
        let p = job().portion(0, 7).unwrap();
        let mut data = vec![0; WORDS];
        data[..4].copy_from_slice(&[7, p.base, 129, 0]);
        let good = 2 << 21 | 127 << 7;
        let expected = [p.base, p.base + 127];
        data[4] = good;
        assert_eq!(p.compact(&data, &expected), Ok(Some(expected.to_vec())));
        for bad in [
            0,
            2 << 21,
            good | 1 << 14,
            good | 1 << 29,
            good | 1 << 31,
            4 << 21,
        ] {
            data[4] = bad;
            assert!(p.compact(&data, &expected).is_err());
        }
        data[4] = good;
        for i in 0..4 {
            data[i] ^= 1;
            assert!(p.compact(&data, &expected).is_err());
            data[i] ^= 1;
        }
        data[4] = 1 << 31 | 4 << 21 | 2 << 14 | 1 << 7;
        let four = [p.base, p.base + 1, p.base + 2, p.base + 3];
        assert_eq!(p.compact(&data, &four), Ok(None));
        data[4] ^= 1;
        assert!(p.compact(&data, &four).is_err());
    }

    #[test]
    fn mask_tail_and_pass_identity() {
        let p = job().portion(0, 9).unwrap();
        let mut packets = vec![vec![0; WORDS]; 4];
        for (i, packet) in packets.iter_mut().enumerate() {
            packet[..4].copy_from_slice(&[9, p.base, p.count, i as u32 + 1]);
        }
        packets[0][5] = 1;
        assert_eq!(p.masks(&packets), Ok(vec![u32::MAX]));
        packets[0][5] = 2;
        assert!(p.masks(&packets).is_err());
        packets[0][5] = 0;
        packets.swap(1, 2);
        assert!(p.masks(&packets).is_err());
    }
}
