//! Evidence from nine alternating A/B pairs for the SHA-256d range example.
//! Each comparison must use the same candidates and verified outputs.
pub type Times = [u64; 9];

pub fn median(mut t: Times) -> u64 {
    t.sort_unstable();
    t[4]
}

pub fn wins(a: Times, b: Times) -> usize {
    a.iter().zip(&b).filter(|(x, y)| y < x).count()
}

pub fn strong(a: Times, b: Times) -> bool {
    // Require an outright majority both when B runs second (5 AB pairs)
    // and when B runs first (4 BA pairs), even if 7/9 passed overall.
    !a.contains(&0)
        && !b.contains(&0)
        && u128::from(median(b)) * 100 <= u128::from(median(a)) * 95
        && wins(a, b) >= 7
        && (0..2).all(|start| (start..9).step_by(2).filter(|&i| b[i] < a[i]).count() >= 3)
}

pub fn second_wins(a: Times, b: Times) -> usize {
    (0..9)
        .filter(|&i| if i % 2 == 0 { b[i] < a[i] } else { a[i] < b[i] })
        .count()
}

/// A live decision is local to a single workload and device. A rollback or
/// correctness failure latches baseline A for the rest of this session.
#[derive(Debug)]
pub struct Monitor {
    use_b: bool,
    losses: u8,
}

impl Monitor {
    pub fn train(samples: &[[Times; 2]; 2]) -> Self {
        Self {
            use_b: samples.iter().all(|&[a, b]| strong(a, b)),
            losses: 0,
        }
    }

    pub fn use_b(&self) -> bool {
        self.use_b
    }

    /// Call at a completed range boundary. True only on the rollback edge.
    pub fn observe(&mut self, [a, b]: [Times; 2]) -> bool {
        if !self.use_b {
            return false;
        }
        self.losses = if strong(b, a) { self.losses + 1 } else { 0 };
        if self.losses == 2 {
            self.disable();
            return true;
        }
        false
    }

    pub fn disable(&mut self) {
        self.use_b = false;
    }
}

#[derive(Debug, PartialEq, Eq, Default)]
pub struct Choice {
    pub trained: bool,
    pub rollback: Option<usize>,
    pub confirmed: bool,
    pub saving: u64,
}

/// Offline recommendation after two training windows and at least three
/// controls. Missing or invalid timings leave the baseline in place.
pub fn choose(samples: &[[Times; 2]]) -> Choice {
    if samples.len() < 5 || samples.iter().flatten().any(|t| t.contains(&0)) {
        return Choice::default();
    }
    let mut monitor = Monitor::train(&[samples[0], samples[1]]);
    let trained = monitor.use_b();
    let controls = &samples[2..];
    let mut good = 0;
    let mut rollback = None;
    let mut savings = Vec::new();
    for (i, &[a, b]) in controls.iter().enumerate() {
        if strong(a, b) {
            good += 1;
        }
        if monitor.observe([a, b]) {
            rollback = Some(i + 1);
            break;
        }
        savings.push(median(a).saturating_sub(median(b)));
    }
    let confirmed = monitor.use_b() && good * 3 >= controls.len() * 2;
    savings.sort_unstable();
    let saving = if confirmed {
        savings[(savings.len() - 1) / 2]
    } else {
        0
    };
    Choice {
        trained,
        rollback,
        confirmed,
        saving,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rollback_and_faults_latch() {
        let good = [[100; 9], [90; 9]];
        let bad = [[90; 9], [100; 9]];
        let mut p = Monitor::train(&[good, good]);
        assert!(p.use_b());
        assert!(!p.observe(bad));
        assert!(!p.observe(good));
        assert!(!p.observe(bad));
        assert!(p.observe(bad));
        assert!(!p.observe(good) && !p.use_b());
        let mut p = Monitor::train(&[good, good]);
        p.disable();
        assert!(!p.observe(good) && !p.use_b());
        assert!(!Monitor::train(&[good, [[0; 9]; 2]]).use_b());
        assert_eq!(choose(&[good; 4]), Choice::default());
    }
}
