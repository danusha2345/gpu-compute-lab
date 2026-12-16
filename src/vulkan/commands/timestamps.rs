//! Vulkan 1.1 timestamps. One query pool per instrumented flight.
use super::{Device, Result, Stage, err, vk};
use crate::vulkan::MAX_JOBS;

const MAX_MARKS: usize = 3 * MAX_JOBS + 1;

/// Device-clock intervals for one submission, summed across its jobs.
/// Upload and download refer to the two GPU copies involving staging.
/// The intervals include ordering and instrumentation at phase boundaries.
/// They exclude host copies and fence waits. Enabling timing can reduce
/// overlap, so use an uninstrumented run for throughput comparisons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpuTiming {
    pub total_ns: u64,
    pub upload_ns: u64,
    pub compute_ns: u64,
    pub download_ns: u64,
}

#[derive(Clone, Copy)]
struct Clock {
    mask: u64,
    period_ns: f64,
}

impl Clock {
    fn new(bits: u32, period_ns: f32) -> Result<Self> {
        // Support is per family. timestampComputeAndGraphics does not
        // describe all devices with a usable dedicated compute queue.
        if !(36..=64).contains(&bits) || !period_ns.is_finite() || period_ns <= 0.0 {
            return Err(format!(
                "Vulkan queue timestamps unavailable (valid bits {bits}, period {period_ns})"
            ));
        }
        Ok(Self {
            mask: u64::MAX >> (64 - bits),
            period_ns: f64::from(period_ns),
        })
    }

    fn decode(self, marks: &[u64]) -> Result<GpuTiming> {
        if !(4..=MAX_MARKS).contains(&marks.len()) || !(marks.len() - 1).is_multiple_of(3) {
            return Err("unexpected Vulkan timestamp count".into());
        }
        let mut elapsed_ticks = 0u128;
        let mut total_ns = 0u64;
        let mut phases = [0u64; 3];
        for (i, pair) in marks.windows(2).enumerate() {
            // Subtract in the native counter domain first, including on
            // 64-bit rollover. Each interval must span less than one wrap.
            elapsed_ticks += u128::from(pair[1].wrapping_sub(pair[0]) & self.mask);
            // Round cumulative positions so phase totals match elapsed
            // time exactly, even when a tick is a fraction of a nanosecond.
            let ns = (elapsed_ticks as f64 * self.period_ns).round();
            if ns >= u64::MAX as f64 {
                return Err("Vulkan timestamp span overflow".into());
            }
            let ns = ns as u64;
            phases[i % 3] += ns - total_ns;
            total_ns = ns;
        }
        let [upload_ns, compute_ns, download_ns] = phases;
        Ok(GpuTiming {
            total_ns,
            upload_ns,
            compute_ns,
            download_ns,
        })
    }
}

pub(super) struct Queries {
    dev: Device,
    pool: vk::QueryPool,
    clock: Clock,
}

impl Queries {
    pub(super) fn new(dev: &Device, bits: u32, period_ns: f32) -> Result<Box<Self>> {
        let clock = Clock::new(bits, period_ns)?;
        let info = vk::QueryPoolCreateInfo::default()
            .query_type(vk::QueryType::TIMESTAMP)
            .query_count(MAX_MARKS as u32);
        // SAFETY: validated queue timestamp support. Each flight owns
        // this pool exclusively and retains it until the fence completes.
        let pool = unsafe { dev.create_query_pool(&info, None) }.map_err(err)?;
        Ok(Box::new(Self {
            dev: dev.clone(),
            pool,
            clock,
        }))
    }

    pub(super) fn begin(&self, cmd: vk::CommandBuffer, count: usize) {
        debug_assert!((1..=MAX_JOBS).contains(&count));
        // SAFETY: reset is part of the recording, so every cached replay
        // resets exactly the entries it will use on this submission.
        unsafe {
            self.dev
                .cmd_reset_query_pool(cmd, self.pool, 0, (3 * count + 1) as u32)
        };
        self.mark(cmd, 0);
    }

    pub(super) fn mark(&self, cmd: vk::CommandBuffer, index: usize) {
        debug_assert!(index < MAX_MARKS);
        // SAFETY: each reset index is written once. Bottom-of-pipe orders
        // earlier work before the timestamp. An execution dependency keeps
        // later phases from starting before that boundary. Data visibility
        // still uses the ordinary copy and compute memory barriers.
        unsafe {
            self.dev
                .cmd_write_timestamp(cmd, Stage::BOTTOM_OF_PIPE, self.pool, index as u32);
            self.dev.cmd_pipeline_barrier(
                cmd,
                Stage::ALL_COMMANDS,
                Stage::ALL_COMMANDS,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[],
            );
        }
    }

    pub(super) fn read(&self, count: usize) -> Result<GpuTiming> {
        let mut raw = [0u64; MAX_MARKS];
        let marks = &mut raw[..3 * count + 1];
        // SAFETY: Flight checks its fence before calling. A single u64
        // per result supplies both the right stride and full valid width.
        // No WAIT or PARTIAL flag: never block or consume incomplete data.
        unsafe {
            self.dev
                .get_query_pool_results(self.pool, 0, marks, vk::QueryResultFlags::TYPE_64)
        }
        .map_err(|e| format!("reading Vulkan timestamps after fence: {e}"))?;
        self.clock.decode(marks)
    }
}

impl Drop for Queries {
    fn drop(&mut self) {
        // SAFETY: released only on idle reconfiguration or after all
        // references have completed. A pending flight retains its pool.
        unsafe { self.dev.destroy_query_pool(self.pool, None) }
    }
}

#[cfg(test)]
mod tests;
