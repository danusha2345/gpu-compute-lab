//! A vendor-independent sequence of bounded copies and a complete CPU reference.
//! All offsets are bytes relative to the payload, not hardware addresses.
#[path = "../kernel/copy_plan.rs"]
pub(crate) mod plan;

pub(crate) use plan::{GUARD, WAVES};
pub(crate) const SRC_BACK: usize = plan::SRC_BACK as usize;
pub(crate) const DST_BACK: usize = plan::DST_BACK as usize;
pub(crate) const LENGTH: usize = plan::LENGTH as usize;
pub(crate) const FRAME: usize = plan::SLOTS * plan::STRIDE as usize;
pub(crate) struct Wave {
    pub source: [u32; FRAME / 4],
    pub expected: [u32; FRAME / 4],
    pub offsets: [usize; plan::BATCH],
}

impl Wave {
    pub fn new(wave: usize) -> Self {
        assert!(wave < WAVES);
        let mut out = Self {
            source: [0; FRAME / 4],
            expected: [GUARD; FRAME / 4],
            offsets: [0; plan::BATCH],
        };
        for (i, offset) in out.offsets.iter_mut().enumerate() {
            let (slot, seq) = plan::transfer(wave, i);
            *offset = slot as usize * plan::STRIDE as usize;
            for word in 0..LENGTH / 4 {
                let data = plan::value(seq, word as u32);
                let pos = *offset / 4 + word;
                out.source[pos] = data;
                out.expected[pos + 1] = data;
            }
        }
        out
    }
    pub fn verify(&self, words: &[u32]) -> Result<(), String> {
        crate::validate(words, &self.expected)
    }
}

#[test]
fn verify_every_copy_including_guards() {
    let mut crossings = 0;
    for wave in 0..WAVES {
        let data = Wave::new(wave);
        let mut got = [GUARD; FRAME / 4];
        for offset in data.offsets {
            crossings += usize::from(
                offset < SRC_BACK.min(DST_BACK) && offset + LENGTH > SRC_BACK.max(DST_BACK),
            );
            let pos = offset / 4;
            got[pos + 1..pos + 1 + LENGTH / 4].copy_from_slice(&data.source[pos..pos + LENGTH / 4]);
        }
        data.verify(&got).unwrap();
        got[0] ^= 1;
        assert!(data.verify(&got).is_err());
    }
    assert_eq!(crossings, 2);
}
