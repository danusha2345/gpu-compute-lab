//! Repeatable offline probes. Each process uses one explicitly selected GPU.
use super::mining::{COUNT, REPS, bases, job, masks, prefixes, queue, template};
use gpu_compute_lab::{
    ComputeQueue,
    driver::Adapter,
    scheduler::{Device, Job, JobEpoch, Pool},
    validate,
    vulkan::Queue,
};
use std::{sync::mpsc, time::Instant};
type Result<T> = std::result::Result<T, String>;

// Match vk_compute's launch geometry, warmup, inputs and timed interval.
// Keep the CPU oracle outside all six launches to avoid changing GPU clocks.
pub fn compare(a: &Adapter) -> Result<()> {
    const PACK: usize = 8;
    let header = template();
    let mut q = queue(a, COUNT / PACK)?;
    q.set_group(128)?;
    q.set_table(&job(&header, PACK, false))?;
    let mut cases = Vec::new();
    for round in 0..=REPS {
        let first = (round * COUNT) as u32;
        cases.push((
            bases(first, PACK, COUNT),
            masks(&prefixes(&header, first, COUNT)?, PACK),
        ));
    }
    let mut times = [0u64; REPS];
    let mut hits = 0;
    for (i, (mut data, expected)) in cases.into_iter().enumerate() {
        let start = Instant::now();
        q.execute(&mut data, 1)?;
        let ns = start.elapsed().as_nanos() as u64;
        if i != 0 {
            times[i - 1] = ns;
        }
        validate(&data, &expected)?;
        hits += data.iter().map(|x| x.count_ones()).sum::<u32>();
    }
    if hits != 6142 || times.contains(&0) {
        return Err("invalid timing or incomplete reference results".into());
    }
    let mut sorted = times;
    sorted.sort_unstable();
    let us = sorted[REPS / 2] as f64 / 1000.;
    println!(
        "PASS direct pci={} pack={PACK} nonces={} hits={hits} median_us={us:.1} MH_s={:.3} warmup=1 repeats={REPS} verified_masks={} samples_ns={times:?}",
        a.pci(),
        COUNT * (REPS + 1),
        COUNT as f64 / us,
        COUNT / PACK * (REPS + 1)
    );
    Ok(())
}

const WIDTH: usize = 257;
struct SwitchProbe {
    gpu: Queue,
    old: Option<JobEpoch>,
    new_table: [u32; 256],
    signal: mpsc::Sender<Instant>,
}
impl ComputeQueue for SwitchProbe {
    fn execute(&mut self, data: &mut [u32], steps: u32) -> Result<()> {
        self.gpu.execute(data, steps)?;
        if let Some(old) = self.old.take() {
            // Model notification precisely between GPU completion and handoff.
            validate(data, &prefixes(&template(), 0, WIDTH)?)?;
            old.cancel();
            self.signal
                .send(Instant::now())
                .map_err(|e| e.to_string())?;
            self.gpu.set_table(&self.new_table)?;
        }
        Ok(())
    }
}

pub fn switch(adapter: Adapter) -> Result<()> {
    let mut changed = template();
    changed[6] ^= 0x5d;
    changed[75] ^= 0x5d;
    let expected = prefixes(&changed, 0, WIDTH)?;
    if expected == prefixes(&template(), 0, WIDTH)? {
        return Err("degenerate job switch fixture".into());
    }
    let device = Device {
        node: "local".into(),
        pci: adapter.pci().to_owned(),
        backend: adapter.backend(),
    };
    let old = JobEpoch::default();
    let token = old.clone();
    let (signal, when) = mpsc::channel();
    let mut pool = Pool::build(vec![device], WIDTH, move |_| {
        let mut gpu = queue(&adapter, WIDTH)?;
        gpu.set_table(&job(&template(), 1, true))?;
        Ok(Box::new(SwitchProbe {
            gpu,
            old: Some(token.clone()),
            new_table: job(&changed, 1, true),
            signal: signal.clone(),
        }))
    })?;
    let range = |i: usize| Job {
        data: bases((i * WIDTH) as u32, 1, WIDTH),
        steps: 1,
    };
    if pool
        .execute_current((0..16).map(range).collect(), &old)?
        .is_some()
        || old.publish_if_current(|| ()).is_some()
    {
        return Err("stale handoff".into());
    }
    let revoked = when.try_recv().map_err(|e| e.to_string())?;
    let next = JobEpoch::default();
    let batch = pool
        .execute_current(vec![range(0)], &next)?
        .ok_or("missing new work")?;
    let first = &batch.jobs[0];
    validate(&first.data, &expected)?;
    let delay = first
        .started
        .checked_duration_since(revoked)
        .ok_or("early dispatch")?;
    next.publish_if_current(|| println!(
        "PASS switch old_published=0 next_prefixes={WIDTH} reused_queue=true cancel_to_next_call_us={:.1}",
        delay.as_secs_f64() * 1e6
    )).ok_or_else(|| "new epoch expired".into())
}
