//! End-to-end tuning for the built-in step shader, including both transfers.
use super::Queue;
use crate::{ComputeQueue, input, reference, validate};
use std::time::Instant;

const WORDS: usize = 65_537;
const STEPS: u32 = 7;
const REPEATS: usize = 7;

#[derive(Debug)]
pub struct Tuning {
    pub selected: u32,
    /// (workgroup width, median elapsed host nanoseconds per execute).
    pub medians_ns: Vec<(u32, u64)>,
    /// Includes every word checked in the untimed warmups.
    pub checked_words: usize,
}

fn order(count: usize, round: usize) -> impl Iterator<Item = usize> {
    (0..count).cycle().skip(round).take(count)
}

fn median(mut samples: [u64; REPEATS]) -> u64 {
    samples.sort_unstable();
    samples[REPEATS / 2]
}

fn select(default: u32, medians: &[(u32, u64)]) -> Result<u32, String> {
    let &(_, baseline) = medians
        .iter()
        .find(|&&(g, _)| g == default)
        .ok_or("active Vulkan group is missing from candidates")?;
    let &(group, best) = medians
        .iter()
        .min_by_key(|&&(_, ns)| ns)
        .ok_or("no Vulkan workgroups")?;
    // Compare the reduction in elapsed time relative to the current group.
    // Keep the current group on ties or an improvement smaller than 3%.
    if best == baseline || u128::from(best) * 100 > u128::from(baseline) * 97 {
        Ok(default)
    } else {
        Ok(group)
    }
}

impl Queue {
    /// Resets the lookup table to the identity and leaves the winner active.
    /// Abort immediately on any queue error or CPU mismatch, without replay.
    pub fn tune(&mut self) -> Result<Tuning, String> {
        if !self.builtin {
            return Err("calibration requires the built-in shader".into());
        }
        if self.words() != WORDS {
            return Err(format!("Vulkan tuning requires {WORDS} words"));
        }
        let groups = self.groups().to_vec();
        let default = self.group();
        if !groups.contains(&default) {
            return Err("active Vulkan group is missing from candidates".into());
        }
        self.set_table(&std::array::from_fn(|j| j as u32))?;
        let mut samples = vec![[0u64; REPEATS]; groups.len()];
        let mut checked_words = 0;
        // Round zero warms every candidate before any timed launch. Rotate
        // the first group each round to distribute order and clock effects.
        for round in 0..=REPEATS {
            for i in order(groups.len(), round) {
                let group = groups[i];
                self.set_group(group)?;
                // Distinct inputs detect stale readback across groups/rounds.
                let mut actual = input(WORDS, 0x58af_910b ^ ((round as u32) << 16) ^ group);
                let mut expected = actual.clone();
                reference(&mut expected, STEPS);
                if round == 0 {
                    self.execute(&mut actual, STEPS)?;
                } else {
                    let start = Instant::now();
                    self.execute(&mut actual, STEPS)?;
                    let elapsed = start.elapsed();
                    samples[i][round - 1] = elapsed
                        .as_nanos()
                        .try_into()
                        .map_err(|_| "Vulkan tuning duration overflow")?;
                }
                validate(&actual, &expected)
                    .map_err(|e| format!("Vulkan group {group}, round {round}: {e}"))?;
                checked_words += WORDS;
            }
        }
        let medians_ns: Vec<_> = groups
            .into_iter()
            .zip(samples.into_iter().map(median))
            .collect();
        let selected = select(default, &medians_ns)?;
        self.set_group(selected)?;
        Ok(Tuning {
            selected,
            medians_ns,
            checked_words,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_round_visits_every_group_once() {
        assert_eq!(order(3, 1).collect::<Vec<_>>(), [1, 2, 0]);
        assert_eq!(order(3, 2).collect::<Vec<_>>(), [2, 0, 1]);
        assert_eq!(order(3, 3).collect::<Vec<_>>(), [0, 1, 2]);
        for count in 1..=8 {
            for round in 0..=REPEATS {
                let mut indices: Vec<_> = order(count, round).collect();
                assert_eq!(indices[0], round % count);
                indices.sort_unstable();
                assert!(indices.into_iter().eq(0..count));
            }
        }
    }

    #[test]
    fn median_resists_extremes_and_preserves_duplicates() {
        assert_eq!(median([u64::MAX, 1, 0, 100, 7, 8, 6]), 7);
        assert_eq!(median([10, 20, 10, 5, 20, 20, 20]), 20);
    }

    #[test]
    fn select_requires_three_percent_less_time() {
        assert_eq!(select(64, &[(32, 971), (64, 1000)]).unwrap(), 64);
        assert_eq!(select(64, &[(32, 970), (64, 1000)]).unwrap(), 32);
        assert_eq!(select(64, &[(32, 0), (64, 0)]).unwrap(), 64);
        assert_eq!(
            select(64, &[(64, u64::MAX), (32, u64::MAX - 1)]).unwrap(),
            64
        );
        assert!(select(64, &[(32, 900)]).is_err());
        assert!(select(64, &[]).is_err());
    }
}
