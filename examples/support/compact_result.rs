//! The wire header precedes a dense, unordered list of absolute nonces.
use super::{COUNT, PACK, Result, WORDS, mining};
use gpu_compute_lab::scheduler::JobEpoch;

pub const HEADER: usize = 6;
pub const LIMIT: usize = WORDS - HEADER;

#[derive(Clone, Copy)]
pub struct Task {
    pub generation: u32,
    pub header: [u8; 76],
    pub target: u32,
    pub capacity: usize,
}

impl Task {
    pub fn expected(&self, base: u32) -> Result<Vec<u32>> {
        let values = mining::prefixes(&self.header, base, COUNT)?;
        Ok(values
            .into_iter()
            .enumerate()
            .filter(|&(_, prefix)| prefix <= self.target)
            .map(|(i, _)| base + i as u32)
            .collect())
    }

    /// Validate before using any device value as a host transfer length.
    pub fn decode(&self, base: u32, header: [u32; HEADER]) -> Result<Receipt> {
        let [id, first, count, written, overflow, total] = header;
        let total = total as usize;
        if [id, first, count] != [self.generation, base, COUNT as u32]
            || self.capacity > LIMIT
            || total > COUNT
            || written as usize != self.capacity.min(total)
            || overflow != u32::from(total > self.capacity)
        {
            return Err(format!("bad compact header {header:?}"));
        }
        Ok(Receipt {
            total,
            retry: overflow != 0,
        })
    }
}

#[derive(Clone, Copy)]
pub struct Receipt {
    pub total: usize,
    pub retry: bool,
}

pub fn expand(base: u32, masks: &[u32]) -> Result<Vec<u32>> {
    if masks.len() != WORDS || u64::from(base) + COUNT as u64 > 1 << 32 {
        return Err("invalid mask range".into());
    }
    let mut list = Vec::new();
    for (i, &mask) in masks.iter().enumerate() {
        if mask >> PACK != 0 {
            return Err(format!("out-of-pack bit at mask {i}"));
        }
        let mut bits = mask;
        while bits != 0 {
            list.push(base + (i * PACK) as u32 + bits.trailing_zeros());
            bits &= bits - 1;
        }
    }
    Ok(list)
}

/// One gate per logical range. A retry never owns a second gate.
#[derive(Default)]
pub struct Publication {
    pub hits: Option<Vec<u32>>,
}

impl Publication {
    pub fn verify_and_publish(
        &mut self,
        epoch: &JobEpoch,
        mut hits: Vec<u32>,
        expected: &[u32],
    ) -> Result<bool> {
        hits.sort_unstable(); // Never deduplicate. A duplicate is an error.
        if hits != expected {
            let mismatch = hits.iter().zip(expected).position(|(a, b)| a != b);
            return Err(format!(
                "got {} hits, expected {}, first mismatch {mismatch:?}",
                hits.len(),
                expected.len()
            ));
        }
        if self.hits.is_some() {
            return Err("range already published".into());
        }
        Ok(epoch
            .publish_if_current(|| self.hits = Some(hits))
            .is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_header_rejects_corruption_and_distinguishes_one_extra() {
        let t = Task {
            generation: 12,
            header: [0; 76],
            target: 1,
            capacity: 7,
        };
        let h = [12, 3, COUNT as u32, 7, 0, 7];
        assert!(!t.decode(3, h).unwrap().retry);
        for i in 0..HEADER {
            let mut bad = h;
            bad[i] ^= 1;
            assert!(t.decode(3, bad).is_err());
        }
        let mut more = h;
        more[4] = 1;
        more[5] = 8;
        assert!(t.decode(3, more).unwrap().retry);
        more[5] = u32::MAX;
        assert!(t.decode(3, more).is_err());
    }

    #[test]
    fn exact_set_only_once_and_only_while_current() {
        let mut p = Publication::default();
        let epoch = JobEpoch::default();
        let expected = [11, 12];
        for bad in [vec![11], vec![11, 11], vec![11, 12, 13]] {
            assert!(p.verify_and_publish(&epoch, bad, &expected).is_err());
        }
        epoch.cancel();
        assert!(
            !p.verify_and_publish(&epoch, vec![12, 11], &expected)
                .unwrap()
        );
        assert!(p.hits.is_none());
        let current = JobEpoch::default();
        assert!(
            p.verify_and_publish(&current, vec![12, 11], &expected)
                .unwrap()
        );
        assert!(
            p.verify_and_publish(&current, vec![12, 11], &expected)
                .is_err()
        );
        assert_eq!(p.hits.unwrap(), expected);
    }

    #[test]
    fn last_nonce_and_high_mask_bits() {
        let mut masks = vec![0; WORDS];
        masks[WORDS - 1] = 1 << (PACK - 1);
        let last = u32::MAX - COUNT as u32 + 1;
        assert_eq!(expand(last, &masks).unwrap(), [u32::MAX]);
        assert!(expand(last + 1, &masks).is_err());
        masks[0] = 1 << PACK;
        assert!(expand(0, &masks).is_err());
    }
}
