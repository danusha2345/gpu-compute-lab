// SPDX-License-Identifier: GPL-2.0-only
use super::*;

#[derive(Default)]
struct Model {
    live: Vec<Step>,
    entered: Vec<Step>,
    released: Vec<Step>,
    traces: Vec<(u64, u32, i32, bool)>,
    drained: bool,
    stuck: bool,
    fail: Option<Step>,
    reports_fail: bool,
}
impl Resources for Model {
    fn enter(&mut self, step: Step, epoch: u64, fault: u32) -> Result<()> {
        assert!(epoch > 0);
        if step == Image {
            assert!(self.live.is_empty());
            self.drained = false;
        }
        self.entered.push(step);
        if step <= Queues {
            self.live.push(step);
        } else {
            assert_eq!(self.live, [Image, Staging, Queues]);
        }
        if self.fail == Some(step) {
            return Err(IO);
        }
        match (fault, step) {
            (1, Image) | (2, Staging) | (3, Queues) => Err(-12),
            (4, Link) => Err(-22),
            (5, Readback) | (7, Handshake) => Err(-110),
            (6 | 9 | 11 | 14, Handshake) => Err(-74),
            (10, Handshake) => Err(-95),
            (12, Handshake) => Err(-5),
            (8 | 13, Handshake) => Err(-116),
            _ => Ok(()),
        }
    }
    fn drain(&mut self) -> Result<()> {
        assert!(!self.drained);
        if self.stuck {
            return Err(BUSY);
        }
        self.drained = true;
        Ok(())
    }
    fn release(&mut self, step: Step) {
        assert!(self.drained);
        assert_eq!(self.live.pop(), Some(step));
        self.released.push(step);
    }
    fn report(&mut self, epoch: u64, fault: u32, rc: i32, held: bool) -> Result<()> {
        assert_eq!(held, !self.live.is_empty());
        self.traces.push((epoch, fault, rc, held));
        if self.reports_fail {
            return Err(-71);
        }
        Ok(())
    }
}

#[test]
fn partial_step_frees_only_acquired_prefix_then_recovers() {
    for (index, step) in STEPS.into_iter().enumerate() {
        let mut b = Boot::new(Model {
            fail: Some(step),
            ..Default::default()
        });
        assert_eq!(b.start(0), Err(IO));
        assert_eq!(b.io.entered, &STEPS[..=index]);
        assert_eq!(
            b.io.released,
            STEPS[..=index.min(2)]
                .iter()
                .rev()
                .copied()
                .collect::<Vec<_>>()
        );
        assert_eq!(b.state, State::Idle);
        b.io.fail = None;
        assert_eq!(b.start(0), Ok(2));
        assert_eq!(b.stop(2), Ok(()));
        assert!(b.io.live.is_empty());
    }
}

#[test]
fn retained_dma_cannot_be_released_or_reused_even_on_late_completion() {
    for fail in STEPS.into_iter().map(Some).chain([None]) {
        let mut b = Boot::new(Model {
            fail,
            stuck: true,
            ..Default::default()
        });
        assert_eq!(b.start(0).and_then(|e| b.stop(e)), Err(BUSY));
        assert_eq!(b.state, State::Retained);
        b.io.stuck = false;
        let held = b.io.live.clone();
        assert_eq!(b.start(0), Err(BUSY));
        assert_eq!(b.stop(1), Err(BUSY));
        assert!(!held.is_empty());
        assert_eq!(b.io.live, held);
        assert!(b.io.released.is_empty());
    }
}

#[test]
fn stale_stop_or_generation_overflow_never_touches_active_mappings() {
    let mut b = Boot::new(Model::default());
    b.epoch = u64::MAX - 2;
    let first = b.start(0).unwrap();
    assert_eq!(b.start(0), Err(BUSY));
    b.stop(first).unwrap();
    let next = b.start(0).unwrap();
    assert_eq!(b.stop(first), Err(BUSY));
    assert_eq!(b.io.live, [Image, Staging, Queues]);
    assert_eq!(b.stop(next), Ok(()));
    assert_eq!(b.stop(next), Err(BUSY));
    assert_eq!(b.start(0), Err(OVERFLOW));
    assert_eq!(b.io.entered.len(), 14);
}

#[test]
fn independent_devices_keep_their_own_epoch_and_failure_state() {
    for n in [1, 3, 5, 8, 37] {
        let mut cards: Vec<_> = (0..n).map(|_| Boot::new(Model::default())).collect();
        for b in &mut cards {
            assert_eq!(b.start(0), Ok(1));
        }
        cards[n / 2].io.stuck = true;
        for (i, b) in cards.iter_mut().enumerate().rev() {
            if i == n / 2 {
                assert_eq!(b.stop(1), Err(BUSY));
            } else {
                b.stop(1).unwrap();
                assert_eq!(b.start(0), Ok(2));
                b.stop(2).unwrap();
                assert!(b.io.live.is_empty());
            }
        }
        assert_eq!(cards[n / 2].io.live, [Image, Staging, Queues]);
    }
}

#[test]
fn guest_schedule_checks_faults_before_two_restarts() {
    let mut b = Boot::new(Model::default());
    b.exercise().unwrap();
    let statuses: Vec<_> = b.io.traces.iter().map(|t| t.2).collect();
    assert_eq!(
        statuses,
        [
            -12, -12, -12, -22, -110, -74, -110, -116, -74, -95, -74, -5, -116, -74, 0, 0
        ]
    );
    assert_eq!(b.epoch, 16);
    assert_eq!(b.io.traces[15], (16, 0, 0, false));
    b.io.reports_fail = true;
    assert_eq!(b.exercise(), Err(-71));
    assert_eq!(b.epoch, 17);
}
