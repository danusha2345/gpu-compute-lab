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
        validate_pool_binding,
    },
    validate,
};
use recovery::{Answer, Worker};
use std::time::Instant;

type Result<T> = std::result::Result<T, String>;
const PACK: usize = 4;
const ORIGINAL: usize = 15;
const FRESH: usize = 8;

// One complete nonce space per derived header. COUNT evenly divides 2^32,
// so no individual range wraps. Keep the original fixture for block zero.
const PER_HEADER: usize = (1usize << 32) / mining::COUNT;

fn range_header(mut header: [u8; 76], index: usize) -> [u8; 76] {
    let block = (index / PER_HEADER) as u64;
    for (byte, salt) in header[8..16].iter_mut().zip(block.to_le_bytes()) {
        *byte ^= salt;
    }
    header
}

fn base(i: usize) -> u32 {
    0xc000_0000u32.wrapping_add(((i % PER_HEADER) * mining::COUNT) as u32)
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
            let cpu = mining::prefixes(&range_header(header, i), base(i), mining::COUNT)?;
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

    fn issue(&mut self, workers: &[Worker], worker: usize, count: usize) -> Result<Vec<Claim>> {
        let mut claims = Vec::new();
        for _ in 0..count {
            claims.push(self.ledger.claim(worker)?.ok_or("missing assignment")?);
        }
        let first = claims.first().ok_or("empty recovery batch")?;
        let header = range_header(self.header, first.index());
        if claims
            .iter()
            .any(|c| range_header(self.header, c.index()) != header)
        {
            return Err("recovery batch straddles two headers".into());
        }
        workers[worker].issue(header, &claims)?;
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

fn exercise_pair(workers: &[Worker], names: &[String], failed: usize) -> Result<()> {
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

const NO_LIVE: &str = "no available Vulkan worker for replay";

fn submit_wave(job: &mut Job, workers: &[Worker]) -> Result<Vec<Vec<Claim>>> {
    (0..workers.len())
        .map(|id| job.issue(workers, id, 2))
        .collect()
}

// Replay only revoked work. Retiring in reverse order makes the original
// contiguous pairs the next entries returned by Ranges::claim.
fn replay(
    job: &mut Job,
    workers: &[Worker],
    original: &[Vec<Claim>],
    lost: &[usize],
    live: &[usize],
) -> Result<usize> {
    if live.is_empty() {
        return Err(NO_LIVE.into());
    }
    let mut count = 0;
    for chunk in lost.chunks(live.len()) {
        let mut active = Vec::new();
        for (&source, &id) in chunk.iter().zip(live) {
            let retry = job.issue(workers, id, 2)?;
            for (new, old) in retry.iter().zip(&original[source]) {
                if new.worker() != id
                    || old.index() != new.index()
                    || new.attempt() <= old.attempt()
                {
                    return Err("replay changed range or reused old attempt".into());
                }
            }
            active.push((id, retry));
        }
        for (id, claims) in active {
            job.collect(&workers[id], &claims)?;
            count += claims.len();
        }
    }
    Ok(count)
}

fn exercise_pool(workers: &[Worker], parity: Option<usize>) -> Result<()> {
    let n = workers.len();
    let count = n.checked_mul(2).ok_or("pool size overflow")?;
    let (case, generation) = match parity {
        Some(0) => ("even", 101),
        Some(_) => ("odd", 103),
        None => ("all", 105),
    };
    let (lost, live): (Vec<_>, Vec<_>) = (0..n).partition(|id| parity.is_none_or(|p| id % 2 == p));
    let mut old = Job::new(generation, count)?;
    let mut fresh = Job::new(generation + 1, count)?;
    for w in workers {
        w.install(old.header, false)?;
    }
    let original = submit_wave(&mut old, workers)?;
    let start = Instant::now();
    for &id in lost.iter().rev() {
        if old.ledger.retire(id) != 2 || old.ledger.retire(id) != 0 {
            return Err("incorrect number of revoked attempts".into());
        }
    }
    for &id in &live {
        old.collect(&workers[id], &original[id])?;
    }

    let outage = live.is_empty();
    let replayed = replay(&mut old, workers, &original, &lost, &live);
    if outage {
        if replayed.as_ref().err().map(String::as_str) != Some(NO_LIVE)
            || old.ledger.published() != 0
        {
            return Err("issued work with no live GPU".into());
        }
    } else if replayed? != 2 * lost.len() || !old.ledger.complete() {
        return Err("survivors failed to cover revoked work".into());
    }
    let progress = old.ledger.published();
    let held_ns = start.elapsed().as_nanos();

    // Until here every retired worker still owned both Vulkan tickets.
    let mut late = Vec::new();
    for &id in &lost {
        let [answer]: [Answer; 1] = workers[id]
            .collect(true)?
            .try_into()
            .map_err(|_| "expected one delayed reply per retired GPU")?;
        check_identity(&answer.claim, &original[id][0])?;
        validate(&answer.bits, &old.expected[answer.claim.index()])?;
        if old.ledger.publish_verified(&answer.claim, || ()) {
            return Err("accepted delayed result of a retired attempt".into());
        }
        late.push(answer);
    }
    let restart = Instant::now();
    if outage {
        // This includes a pool of one. There was no peer to absorb the
        // work. Preserve the ledger and reopen before taking new attempts.
        for &id in &lost {
            workers[id].install(old.header, true)?;
        }
        if replay(&mut old, workers, &original, &lost, &lost)? != count {
            return Err("failed to resume after full outage".into());
        }
    }
    for answer in &late {
        if old.published[answer.claim.index()].as_ref() != Some(&answer.bits)
            || old.ledger.publish_verified(&answer.claim, || ())
        {
            return Err("delayed masks differ from replay or published twice".into());
        }
    }
    let hits = old.finish()?;

    for (id, w) in workers.iter().enumerate() {
        w.install(fresh.header, !outage && lost.binary_search(&id).is_ok())?;
    }
    let active = submit_wave(&mut fresh, workers)?;
    for answer in &late {
        check_identity(&answer.claim, &active[answer.claim.worker()][0])?;
        if fresh.ledger.publish_verified(&answer.claim, || ()) {
            return Err("prior generation published after restoration".into());
        }
    }
    for (w, claims) in workers.iter().zip(&active) {
        fresh.collect(w, claims)?;
    }
    let fresh_hits = fresh.finish()?;
    let recovery_ns = restart.elapsed().as_nanos();
    let revoked = 2 * lost.len();
    println!(
        "PASS recover_pool case={case} workers={n} generation={generation} failed={} survivors={} outstanding_at_fault={revoked} no_live_rejected={} published_before_release={progress} held_ns={held_ns} lost={} late_rejected={} prior_job_rejected={} reissued={revoked} recovered={} fresh={count} recovery_ns={recovery_ns} attempts={} published={} useful_nonces={} hits={hits} fresh_hits={fresh_hits} duplicate=0 stale=0 missing=0",
        lost.len(),
        live.len(),
        usize::from(outage),
        lost.len(),
        late.len(),
        late.len(),
        lost.len(),
        2 * count + revoked,
        2 * count,
        2 * count * mining::COUNT
    );
    Ok(())
}

fn software_count(value: &str) -> Result<usize> {
    let n: usize = value
        .parse()
        .map_err(|_| "expected a positive worker count")?;
    if n == 0 || n.checked_mul(4 * mining::COUNT).is_none() {
        return Err("empty pool or workload size overflow".into());
    }
    Ok(n)
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if std::env::var_os("GCL_REQUIRE_PCI").is_some() {
        return Err("unset GCL_REQUIRE_PCI for recover_queue".into());
    }
    let (n, pool, pci): (usize, bool, &[String]) =
        match args.as_slice() {
            [mode] if mode == "--software" => (2, false, &[]),
            [mode, count] if mode == "--software-pool" => (software_count(count)?, true, &[]),
            [mode, addresses @ ..] if mode == "--pool" && !addresses.is_empty() => {
                validate_pool_binding(addresses)?;
                (addresses.len(), true, addresses)
            }
            [mode, a, b] if mode == "--pair" => {
                check_pair(a, b, std::env::var("GCL_REQUIRE_PAIR").ok().as_deref())?;
                (2, false, &args[1..])
            }
            _ => return Err(
                "usage: recover_queue --software | --pair A B | --pool PCI... | --software-pool N"
                    .into(),
            ),
        };
    // Check every address before creating a worker or opening its context.
    let adapters: Vec<_> = pci
        .iter()
        .map(|addr| Adapter::select(addr, Some(Backend::Vulkan)))
        .collect::<Result<_>>()?;
    let mut unique = std::collections::HashSet::new();
    if adapters.iter().any(|a| !unique.insert(a.pci())) {
        return Err("same Vulkan device twice".into());
    }
    let mut workers = Vec::new();
    let mut names = Vec::new();
    let mut adapters = adapters.into_iter();
    for i in 0..n {
        let adapter = if pci.is_empty() {
            None
        } else {
            Some(adapters.next().ok_or("missing pinned Vulkan adapter")?)
        };
        names.push(
            adapter
                .as_ref()
                .map_or_else(|| format!("software-{i}"), |a| a.pci().to_owned()),
        );
        workers.push(Worker::start(i, adapter)?);
    }
    if pool {
        println!(
            "recover_pool devices={} depth=2 pack={PACK} nonces_per_range={} injected=withheld_reply",
            names.join(","),
            mining::COUNT
        );
        if n > 1 {
            exercise_pool(&workers, Some(0))?;
            exercise_pool(&workers, Some(1))?;
        }
        exercise_pool(&workers, None)?;
    } else {
        for failed in 0..2 {
            exercise_pair(&workers, &names, failed)?;
        }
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
    fn software_count_and_nonce_space_are_independent() {
        for invalid in ["", "0", "-1", "1.2", &usize::MAX.to_string()] {
            assert!(software_count(invalid).is_err());
        }
        assert_eq!(software_count("1").unwrap(), 1);
        assert_eq!(software_count("65537").unwrap(), 65537);
        let header = mining::template();
        let mut seen = std::collections::HashSet::new();
        for i in 0..=PER_HEADER {
            let nonce = base(i);
            assert!(nonce.checked_add(mining::COUNT as u32 - 1).is_some());
            assert!(seen.insert((range_header(header, i), nonce)));
        }
        assert_eq!(base(0), base(PER_HEADER));
        assert_eq!(range_header(header, 0), header);
        assert_ne!(range_header(header, PER_HEADER), header);
    }

    #[test]
    fn no_worker_rejection_preserves_replay_order_and_attempts() {
        let epoch = JobEpoch::default();
        let mut job = Job {
            header: mining::template(),
            ledger: Ranges::new(6, epoch.clone()).unwrap(),
            epoch,
            expected: Vec::new(),
            published: Vec::new(),
        };
        let active: Vec<_> = (0..6)
            .map(|i| job.ledger.claim(i / 2).unwrap().unwrap())
            .collect();
        for i in (0..3).rev() {
            assert_eq!(job.ledger.retire(i), 2);
        }
        assert_eq!(
            replay(&mut job, &[], &[], &[0, 1, 2], &[]).unwrap_err(),
            NO_LIVE
        );
        for prior in active {
            let next = job.ledger.claim(prior.worker()).unwrap().unwrap();
            assert_eq!(prior.index(), next.index());
            assert_eq!(prior.attempt() + 6, next.attempt());
            assert!(!job.ledger.publish_verified(&prior, || panic!()));
            assert!(job.ledger.publish_verified(&next, || {}));
        }
        assert!(job.ledger.complete());
    }

    #[test]
    fn pair_needs_distinct_ordered_pins() {
        let (a, b) = ("0000:01:00.0", "0000:21:00.0");
        let pin = format!("{a},{b}");
        assert!(check_pair(a, b, Some(&pin)).is_ok());
        assert!(check_pair(b, a, Some(&pin)).is_err());
        assert!(check_pair(a, a, Some(&format!("{a},{a}"))).is_err());
        assert!(check_pair(a, b, None).is_err());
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
