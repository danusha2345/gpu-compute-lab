//! Polling is optional. Each wait shares one deadline across all polls and
//! the eventual driver wait, even after a slow fence-status query.
use super::{Duration, Instant, Pipeline, Result};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitPolicy {
    /// Ask Vulkan to wait immediately.
    #[default]
    Blocking,
    /// Check once and block for the remaining budget on a miss.
    PollOnce,
    /// Try a short bounded probe and back off after unsuccessful probes.
    Adaptive,
}

/// Per-pipeline counters. Counts wait decisions, not internal driver calls.
/// Explicit is_ready, try_complete, drain and drop are not measured here.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaitStats {
    pub waits: u64,
    pub polls: u64,
    pub poll_hits: u64,
    pub blocking_calls: u64,
    pub timeouts: u64,
}

#[derive(Default)]
pub(super) struct Controller {
    policy: WaitPolicy,
    stats: WaitStats,
    misses: u8,
    skip: u8,
    extra_us: u8,
}

const MAX_POLLS: u32 = 32;
const MAX_PROBE_US: u8 = 8;

impl Controller {
    fn should_probe(&mut self) -> bool {
        match self.policy {
            WaitPolicy::Blocking => false,
            WaitPolicy::PollOnce => true,
            WaitPolicy::Adaptive if self.skip > 0 => {
                self.skip -= 1;
                false
            }
            WaitPolicy::Adaptive => true,
        }
    }

    fn probe(
        &mut self,
        timeout: Duration,
        mut elapsed: impl FnMut() -> Duration,
        check: &mut impl FnMut(Option<u64>) -> Result<bool>,
    ) -> Result<bool> {
        let adaptive = self.policy == WaitPolicy::Adaptive;
        let probe_budget = timeout.min(Duration::from_micros((2 + self.extra_us) as u64));
        for n in 1..=MAX_POLLS {
            self.stats.polls = self.stats.polls.saturating_add(1);
            if check(None)? {
                self.stats.poll_hits = self.stats.poll_hits.saturating_add(1);
                if adaptive {
                    self.skip = 0;
                    self.misses = 0;
                    // An instant hit doesn't justify a longer spin.
                    if n > 1 {
                        self.extra_us = (self.extra_us + 1).min(MAX_PROBE_US - 2);
                    }
                }
                return Ok(true);
            }
            if !adaptive || elapsed() >= probe_budget {
                break;
            }
            std::hint::spin_loop();
        }
        if adaptive {
            self.extra_us = self.extra_us.saturating_sub(1);
            self.misses = (self.misses + 1).min(6);
            // Reprobe after 1, 3, 7, ... 63 ordinary waits. A probe hit
            // immediately restores the short-latency path.
            self.skip = (1_u8 << self.misses) - 1;
        }
        Ok(false)
    }

    fn block(
        &mut self,
        remaining: Duration,
        mut check: impl FnMut(Option<u64>) -> Result<bool>,
    ) -> Result<bool> {
        self.stats.blocking_calls = self.stats.blocking_calls.saturating_add(1);
        let ns = remaining.as_nanos().min(u64::MAX as u128) as u64;
        let ready = check(Some(ns))?;
        if !ready {
            self.stats.timeouts = self.stats.timeouts.saturating_add(1);
        }
        Ok(ready)
    }

    pub(super) fn wait(
        &mut self,
        timeout: Duration,
        mut check: impl FnMut(Option<u64>) -> Result<bool>,
    ) -> Result<bool> {
        self.stats.waits = self.stats.waits.saturating_add(1);
        if timeout.is_zero() || !self.should_probe() {
            return self.block(timeout, check);
        }
        let start = Instant::now();
        self.timed_probe(timeout, || start.elapsed(), &mut check)
    }

    fn timed_probe(
        &mut self,
        timeout: Duration,
        mut elapsed: impl FnMut() -> Duration,
        check: &mut impl FnMut(Option<u64>) -> Result<bool>,
    ) -> Result<bool> {
        if self.probe(timeout, &mut elapsed, check)? {
            return Ok(true);
        }
        // A zero-time fence check also covers a signal concurrent with
        // expiration, without granting another sleeping wait.
        self.block(timeout.saturating_sub(elapsed()), check)
    }
}

impl Pipeline {
    /// Only switch policies between waves. Reselecting the same policy
    /// restarts its adaptive history. Cumulative statistics stay intact.
    pub fn set_wait_policy(&mut self, policy: WaitPolicy) -> Result<()> {
        self.live()?;
        if self.outstanding() != 0 {
            return Err("finish existing Vulkan tickets before changing wait policy".into());
        }
        self.waiter = Controller {
            policy,
            stats: self.waiter.stats,
            ..Controller::default()
        };
        Ok(())
    }

    pub fn wait_policy(&self) -> WaitPolicy {
        self.waiter.policy
    }

    pub fn wait_stats(&self) -> WaitStats {
        self.waiter.stats
    }

    pub fn reset_wait_stats(&mut self) {
        self.waiter.stats = WaitStats::default();
    }
}

#[cfg(test)]
mod tests;
