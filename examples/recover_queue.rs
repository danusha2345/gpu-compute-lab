//! Offline failover of replayable SHA-256d nonce ranges. No device reset.
#[allow(dead_code)]
#[path = "support/mining.rs"]
mod mining;
#[path = "support/recovery.rs"]
mod recovery;
use gpu_compute_lab::{
    driver::{Adapter, Backend},
    scheduler::{
        JobEpoch,
        ranges::{Claim, Ranges},
    },
    validate,
};
use recovery::{Answer, Worker};
use std::time::Instant;

type Result<T> = std::result::Result<T, String>;
const PACK: usize = 4;
const ORIGINAL: usize = 15;
const FRESH: usize = 8;

fn base(i: usize) -> Result<u32> {
    if i >= ORIGINAL {
        return Err("range outside recovery job".into());
    }
    Ok(0xc000_0000 + (i * mining::COUNT) as u32)
}

struct Job {
    header: [u8; 76],
    epoch: JobEpoch,
    ledger: Ranges,
    expected: Vec<Vec<u32>>,
    published: Vec<Option<Vec<u32>>>,
}

impl Job {
    fn new(generation: u32, count: usize) -> Result<Self> {
        let mut header = mining::template();
        header[..4].copy_from_slice(&generation.to_le_bytes());
        header[72..].copy_from_slice(&generation.to_be_bytes());
        let epoch = JobEpoch::default();
        let ledger = Ranges::new(count, epoch.clone())?;
        let mut expected = Vec::new();
        for i in 0..count {
            let cpu = mining::prefixes(&header, base(i)?, mining::COUNT)?;
            expected.push(mining::masks(&cpu, 32));
        }
        Ok(Self {
            header,
            epoch,
            ledger,
            expected,
            published: vec![None; count],
        })
    }

    fn issue(&mut self, workers: &[Worker; 2], worker: usize, count: usize) -> Result<Vec<Claim>> {
        let mut claims = Vec::new();
        for _ in 0..count {
            claims.push(self.ledger.claim(worker)?.ok_or("missing assignment")?);
        }
        workers[worker].issue(&claims)?;
        Ok(claims)
    }

    fn accept(&mut self, answer: Answer) -> Result<()> {
        let i = answer.claim.index();
        validate(&answer.bits, self.expected.get(i).ok_or("unknown range")?)?;
        let slot = &mut self.published[i];
        if slot.is_some()
            || !self
                .ledger
                .publish_verified(&answer.claim, || *slot = Some(answer.bits))
            || self.ledger.publish_verified(&answer.claim, || ())
        {
            return Err("failed single publication".into());
        }
        Ok(())
    }

    fn collect(&mut self, worker: &Worker, claims: &[Claim]) -> Result<()> {
        let answers = worker.collect(false)?;
        if answers.len() != claims.len() {
            return Err("partial recovery batch".into());
        }
        for (answer, claim) in answers.into_iter().zip(claims) {
            check_identity(&answer.claim, claim)?;
            self.accept(answer)?;
        }
        Ok(())
    }

    fn finish(&self) -> Result<u64> {
        if !self.ledger.complete() || self.published.iter().any(Option::is_none) {
            return Err("incomplete recovery job".into());
        }
        self.epoch.cancel();
        let hits: u64 = self
            .published
            .iter()
            .flatten()
            .flatten()
            .map(|x| u64::from(x.count_ones()))
            .sum();
        if hits == 0 {
            return Err("empty recovery workload".into());
        }
        Ok(hits)
    }
}

fn check_identity(a: &Claim, b: &Claim) -> Result<()> {
    if (a.worker(), a.index(), a.attempt()) != (b.worker(), b.index(), b.attempt()) {
        return Err("wrong recovery completion".into());
    }
    Ok(())
}

fn exercise(workers: &[Worker; 2], names: &[String; 2], failed: usize) -> Result<()> {
    let healthy = 1 - failed;
    let generation = 1 + 2 * failed as u32;
    let mut old = Job::new(generation, ORIGINAL)?;
    let mut fresh = Job::new(generation + 1, FRESH)?;
    for worker in workers {
        worker.install(old.header, false)?;
    }

    // Delayed but still valid. Hold slot 0 until four other ranges publish.
    let slow = old.issue(workers, failed, 1)?;
    let delay = Instant::now();
    for _ in 0..2 {
        let active = old.issue(workers, healthy, 2)?;
        old.collect(&workers[healthy], &active)?;
    }
    let during_delay = old.ledger.published();
    old.collect(&workers[failed], &slow)?;
    let slow_ns = delay.elapsed().as_nanos();
    if during_delay != 4 || old.ledger.published() != 5 {
        return Err("healthy worker blocked on slow peer".into());
    }

    // Both workers acknowledge actual submissions before the failure.
    // Leave the failed worker's two tickets unread until all work is done.
    let lost = old.issue(workers, failed, 2)?;
    let held = Instant::now();
    let active = old.issue(workers, healthy, 2)?;
    let failure = Instant::now();
    if old.ledger.retire(failed) != 2 || old.ledger.retire(failed) != 0 {
        return Err("retired the wrong attempts".into());
    }
    old.collect(&workers[healthy], &active)?;
    let progress_ns = failure.elapsed().as_nanos();
    let retry = old.issue(workers, healthy, 2)?;
    for (previous, new) in lost.iter().zip(&retry) {
        if new.index() != previous.index()
            || new.attempt() <= previous.attempt()
            || new.worker() == previous.worker()
        {
            return Err("wrong reassignment".into());
        }
    }
    old.collect(&workers[healthy], &retry)?;
    let retry_ns = failure.elapsed().as_nanos();
    for _ in 0..3 {
        let active = old.issue(workers, healthy, 2)?;
        old.collect(&workers[healthy], &active)?;
    }
    if !old.ledger.complete()
        || old.ledger.published() != ORIGINAL
        || old.ledger.claim(healthy)?.is_some()
    {
        return Err("healthy worker did not cover all missing ranges".into());
    }
    let held_ns = held.elapsed().as_nanos();

    // Consume the first delayed GPU result, discard the second unread.
    let [late]: [Answer; 1] = workers[failed]
        .collect(true)?
        .try_into()
        .map_err(|_| "unexpected number of delayed answers")?;
    check_identity(&late.claim, &lost[0])?;
    let index = late.claim.index();
    validate(&late.bits, &old.expected[index])?;
    if old.published[index].as_ref() != Some(&late.bits)
        || old.ledger.publish_verified(&late.claim, || ())
    {
        return Err("late answer differs or was republished".into());
    }
    let hits = old.finish()?;

    // Reopen only the retired pipeline. Both workers then receive a new
    // header. A same-numbered live claim must reject the old job's answer.
    let recovery = Instant::now();
    workers[failed].install(fresh.header, true)?;
    workers[healthy].install(fresh.header, false)?;
    for round in 0..2 {
        let left = fresh.issue(workers, failed, 2)?;
        let right = fresh.issue(workers, healthy, 2)?;
        if round == 1 {
            check_identity(&late.claim, &left[1])?;
            if fresh.ledger.publish_verified(&late.claim, || ()) {
                return Err("old job crossed recovery boundary".into());
            }
        }
        fresh.collect(&workers[failed], &left)?;
        fresh.collect(&workers[healthy], &right)?;
    }
    let fresh_hits = fresh.finish()?;
    let recovery_ns = recovery.elapsed().as_nanos();
    println!(
        "PASS recover_queue injected=withheld_reply failed={} survivor={} generation={generation} pack={PACK} depth=2 nonces_per_range={} slow_progress={during_delay} slow_ns={slow_ns} outstanding_at_fault=2 survivor_progress={} reissued=2 indices={},{} old_attempts={},{} retry_attempts={},{} progress_ns={progress_ns} retry_ns={retry_ns} held_ns={held_ns} lost=1 late_rejected=1 prior_job_rejected=1 stale=0 duplicate=0 original={ORIGINAL} hits={hits} recovered=4 fresh={FRESH} fresh_hits={fresh_hits} recovery_ns={recovery_ns} attempts={} published={} useful_nonces={}",
        names[failed],
        names[healthy],
        mining::COUNT,
        ORIGINAL - 5,
        lost[0].index(),
        lost[1].index(),
        lost[0].attempt(),
        lost[1].attempt(),
        retry[0].attempt(),
        retry[1].attempt(),
        ORIGINAL + 2 + FRESH,
        ORIGINAL + FRESH,
        (ORIGINAL + FRESH) * mining::COUNT,
    );
    Ok(())
}

fn check_pair(a: &str, b: &str, required: Option<&str>) -> Result<()> {
    let key = format!("{a},{b}").to_ascii_lowercase();
    if a.len() != 12 || b.len() != 12 || a.eq_ignore_ascii_case(b) || required != Some(&key) {
        return Err(format!(
            "expected two distinct canonical PCI addresses and GCL_REQUIRE_PAIR={key}"
        ));
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if std::env::var_os("GCL_REQUIRE_PCI").is_some() {
        return Err("unset GCL_REQUIRE_PCI for recover_queue".into());
    }
    let adapters = match args.as_slice() {
        [mode] if mode == "--software" => [None, None],
        [mode, a, b] if mode == "--pair" => {
            check_pair(a, b, std::env::var("GCL_REQUIRE_PAIR").ok().as_deref())?;
            let a = Adapter::select(a, Some(Backend::Vulkan))?;
            let b = Adapter::select(b, Some(Backend::Vulkan))?;
            if a.pci() == b.pci() {
                return Err("same Vulkan device twice".into());
            }
            [Some(a), Some(b)]
        }
        _ => return Err("usage: recover_queue --software | --pair <PCI-A> <PCI-B>".into()),
    };
    let names = std::array::from_fn(|i| {
        adapters[i]
            .as_ref()
            .map_or_else(|| format!("software-{i}"), |a| a.pci().to_owned())
    });
    let [a, b] = adapters;
    let workers = [Worker::start(0, a)?, Worker::start(1, b)?];
    for failed in 0..2 {
        exercise(&workers, &names, failed)?;
    }
    for worker in workers {
        worker.close()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pair_needs_distinct_ordered_pins() {
        let (a, b) = ("0000:01:00.0", "0000:21:00.0");
        let pin = format!("{a},{b}");
        assert!(check_pair(a, b, Some(&pin)).is_ok());
        assert!(check_pair(b, a, Some(&pin)).is_err());
        assert!(check_pair(a, a, Some(&format!("{a},{a}"))).is_err());
        assert!(check_pair(a, b, None).is_err());
        assert!(base(ORIGINAL).is_err());
    }

    #[test]
    fn corrupted_or_superseded_answers_never_publish() {
        let epoch = JobEpoch::default();
        let mut job = Job {
            header: mining::template(),
            ledger: Ranges::new(1, epoch.clone()).unwrap(),
            epoch,
            expected: vec![vec![1, 2]],
            published: vec![None],
        };
        let old = job.ledger.claim(0).unwrap().unwrap();
        assert_eq!(job.ledger.retire(0), 1);
        let current = job.ledger.claim(1).unwrap().unwrap();
        assert!(
            job.accept(Answer {
                claim: old,
                bits: vec![1, 2]
            })
            .is_err()
        );
        assert!(
            job.accept(Answer {
                claim: current.clone(),
                bits: vec![1, 3]
            })
            .is_err()
        );
        assert_eq!(job.ledger.published(), 0);
        job.accept(Answer {
            claim: current.clone(),
            bits: vec![1, 2],
        })
        .unwrap();
        assert!(
            job.accept(Answer {
                claim: current,
                bits: vec![1, 2]
            })
            .is_err()
        );
        assert_eq!(job.finish().unwrap(), 2);
    }
}
