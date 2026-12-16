//! Long-lived SHA-256d scanner. Each ticket owns a claim in exactly one
//! generation. The queue path has no fixed start nonce or 16-job limit.
use super::mining::{self, COUNT, TARGET, job_for, masks_for, merge_masks, prefixes, template};
use gpu_compute_lab::{
    driver::{Adapter, Backend},
    scheduler::{
        JobEpoch,
        ranges::{Claim, Ranges},
    },
    validate,
    vulkan::{Pipeline, Queue, Ticket},
};
use std::{
    collections::VecDeque,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;
const PACK: usize = 4;
const GROUP: u32 = 128;
const SHORT: usize = 8192;

#[derive(Clone, Copy)]
pub(super) struct Work {
    pub(super) generation: u64,
    pub(super) header: [u8; 76],
    pub(super) target: u32,
    pub(super) base: u32,
    pub(super) first: usize,
    pub(super) width: usize,
    pub(super) ranges: usize,
}

impl Work {
    // Index zero may be a short prefix. Every following range is full,
    // contiguous and disjoint, including when the last nonce is u32::MAX.
    pub(super) fn span(&self, index: usize) -> Result<(u32, usize)> {
        if index >= self.ranges
            || !(32..=COUNT).contains(&self.width)
            || !self.width.is_multiple_of(32)
            || !(self.first == self.width || self.first == SHORT && self.width == COUNT)
        {
            return Err("invalid scanner geometry".into());
        }
        let (offset, len) = if index == 0 {
            (0, self.first)
        } else {
            let off = (index - 1)
                .checked_mul(self.width)
                .and_then(|n| n.checked_add(self.first))
                .ok_or("nonce offset overflow")?;
            (off, self.width)
        };
        let base = self
            .base
            .checked_add(u32::try_from(offset).map_err(|_| "nonce offset overflow")?)
            .ok_or("nonce base overflow")?;
        base.checked_add((len - 1) as u32)
            .ok_or("nonce range wraps")?;
        Ok((base, len))
    }
    fn expected(&self, index: usize) -> Result<Vec<u32>> {
        let (base, len) = self.span(index)?;
        Ok(masks_for(
            &prefixes(&self.header, base, len)?,
            32,
            self.target,
        ))
    }
}

struct Task {
    work: Work,
    epoch: JobEpoch,
    ledger: Ranges,
}

impl Task {
    fn new(work: Work) -> Result<Self> {
        work.span(work.ranges.checked_sub(1).ok_or("empty scanner job")?)?;
        let epoch = JobEpoch::default();
        let ledger = Ranges::new(work.ranges, epoch.clone())?;
        Ok(Self {
            work,
            epoch,
            ledger,
        })
    }

    fn publish(
        &mut self,
        claim: &Claim,
        bits: &[u32],
        expected: &[u32],
        send: impl FnOnce(&Claim, &[u32]),
    ) -> Result<()> {
        if self.work.span(claim.index())?.1 / 32 != bits.len() {
            return Err("invalid scanner mask length".into());
        }
        validate(bits, expected)?;
        if !self.ledger.publish_verified(claim, || send(claim, bits)) {
            return Err("stale or duplicate scanner result".into());
        }
        Ok(())
    }
}

// A Pipeline has one immutable buffer geometry. Upload the current table
// lazily on first use per lane. Both lanes share the same issue limit.
struct Lane {
    pipe: Pipeline,
    loaded: Option<u64>,
    scratch: Vec<u32>,
    masks: Vec<u32>,
}

impl Lane {
    fn new(adapter: Option<&Adapter>, depth: usize, count: usize) -> Result<Self> {
        let n = count / PACK;
        let mut q = match adapter {
            Some(a) => mining::queue(a, n)?,
            // SAFETY: in-tree pow.spv uses n guarded independent invocations,
            // exactly src[i], dst[i] and the 256-word read-only job table.
            None => unsafe { Queue::software_with_spirv(n, include_bytes!("../shaders/pow.spv"))? },
        };
        q.set_group(GROUP)?;
        Ok(Self {
            pipe: q.into_pipeline(depth, 1)?,
            loaded: None,
            scratch: vec![0; n],
            masks: vec![0; count / 32],
        })
    }

    fn submit(&mut self, work: &Work, base: u32) -> Result<Ticket> {
        if self.loaded != Some(work.generation) {
            self.pipe
                .set_table(&job_for(&work.header, PACK, false, work.target))?;
            self.loaded = Some(work.generation);
        }
        for (i, x) in self.scratch.iter_mut().enumerate() {
            *x = base + (PACK * i) as u32;
        }
        // submit snapshots scratch into private staging before returning.
        self.pipe
            .submit(std::slice::from_ref(&self.scratch), 1)?
            .ok_or_else(|| "unexpected scanner backpressure".into())
    }
}

struct Pending {
    lane: usize,
    claim: Claim,
    ticket: Ticket,
}

pub(super) struct Scanner {
    lanes: Vec<Lane>,
    pending: VecDeque<Pending>,
    current: Task,
}

impl Scanner {
    pub(super) fn new(adapter: Option<&Adapter>, depth: usize, work: Work) -> Result<Self> {
        let current = Task::new(work)?;
        let mut lanes = vec![Lane::new(adapter, depth, work.width)?];
        if work.width == COUNT {
            lanes.push(Lane::new(adapter, depth, SHORT)?);
        }
        Ok(Self {
            lanes,
            pending: VecDeque::with_capacity(depth),
            current,
        })
    }
    pub(super) fn depth(&self) -> usize {
        self.lanes[0].pipe.depth()
    }
    pub(super) fn submissions(&self) -> u64 {
        self.lanes.iter().map(|l| l.pipe.submissions()).sum()
    }
    pub(super) fn issue(&mut self) -> Result<bool> {
        // No claim is consumed on backpressure.
        if self.pending.len() >= self.depth() {
            return Ok(false);
        }
        let Some(claim) = self.current.ledger.claim(0)? else {
            return Ok(false);
        };
        let (base, len) = self.current.work.span(claim.index())?;
        let lane = usize::from(len != self.current.work.width);
        let ticket = match self.lanes[lane].submit(&self.current.work, base) {
            Ok(t) => t,
            Err(e) => {
                self.current.epoch.cancel();
                return Err(e);
            }
        };
        self.pending.push_back(Pending {
            lane,
            claim,
            ticket,
        });
        Ok(true)
    }

    pub(super) fn finish(
        &mut self,
        expected: &[u32],
        send: impl FnOnce(&Claim, &[u32]),
    ) -> Result<()> {
        let item = self.pending.front().ok_or("scanner queue empty")?;
        let lane = &mut self.lanes[item.lane];
        // A timeout retains both the ticket and the claim for a later wait.
        lane.pipe
            .wait(item.ticket, std::slice::from_mut(&mut lane.scratch))?;
        let item = self.pending.pop_front().ok_or("lost scanner claim")?;
        let result = merge_masks(&lane.scratch, PACK, &mut lane.masks, |x| x).and_then(|()| {
            self.current
                .publish(&item.claim, &lane.masks, expected, send)
        });
        if result.is_err() {
            self.current.epoch.cancel();
        }
        result
    }

    pub(super) fn replace(&mut self, next: Work) -> Result<Instant> {
        if next.generation <= self.current.work.generation {
            return Err("scanner generation must increase".into());
        }
        if next.width != self.current.work.width {
            return Err("scanner range width changed".into());
        }
        self.current.epoch.cancel();
        for lane in &mut self.lanes {
            lane.pipe.drain_discard()?;
        }
        let drained = Instant::now();
        let mut replacement = Task::new(next)?;
        for p in self.pending.drain(..) {
            if self.lanes[p.lane].pipe.is_ready(p.ticket).is_ok()
                || self.current.ledger.publish_verified(&p.claim, || ())
                || replacement.ledger.publish_verified(&p.claim, || ())
            {
                return Err("old ticket or claim accepted after scanner switch".into());
            }
        }
        self.current = replacement;
        Ok(drained)
    }
}

// Deterministic control stream. Publish the first result immediately, then
// keep scanning full jobs at the selected depth before the next cancellation.
const SWITCHES: usize = 100;
const USEFUL: usize = 5;
const DEPTHS: [usize; 2] = [1, 2];
const BASES: [u32; 2] = [0xf000_0000, 0x7000_0000];

struct Replay {
    work: Work,
    expected: Vec<Vec<u32>>,
}

impl Replay {
    fn new(i: usize, first: usize, base: u32) -> Result<Self> {
        Self::prepare(Self::work(i, first, base, COUNT, SWITCHES)?)
    }

    fn work(i: usize, first: usize, base: u32, width: usize, switches: usize) -> Result<Work> {
        let mut header = template();
        header[..4].copy_from_slice(&(i as u32).to_le_bytes());
        header[72..].copy_from_slice(&(i as u32).to_be_bytes());
        Ok(Work {
            generation: i as u64 + 1,
            header,
            target: if i.is_multiple_of(2) {
                TARGET
            } else {
                TARGET / 2
            },
            base: base
                .checked_add((i * 7) as u32)
                .ok_or("replay base overflow")?,
            first,
            width,
            ranges: USEFUL + if i == switches { 0 } else { 2 },
        })
    }

    fn prepare(work: Work) -> Result<Self> {
        let expected = (0..USEFUL)
            .map(|j| work.expected(j))
            .collect::<Result<_>>()?;
        Ok(Self { work, expected })
    }

    fn take(&self, s: &mut Scanner, i: usize) -> Result<u64> {
        let mut receipt = None;
        s.finish(&self.expected[i], |c, masks| {
            receipt = Some((
                c.index(),
                c.attempt(),
                masks.iter().map(|x| u64::from(x.count_ones())).sum(),
            ));
        })?;
        let (index, attempt, hits) = receipt.ok_or("missing scanner publication")?;
        if index != i || attempt != (i + 1) as u64 || s.current.ledger.published() != i + 1 {
            return Err("missing, duplicate or unordered scanner publication".into());
        }
        Ok(hits)
    }

    fn first(&self, s: &mut Scanner) -> Result<u64> {
        if !s.issue()? {
            return Err("first scanner submission rejected".into());
        }
        self.take(s, 0)
    }

    fn rest(&self, s: &mut Scanner) -> Result<u64> {
        let mut issued = 1;
        let mut hits = 0;
        for i in 1..USEFUL {
            while issued < USEFUL && s.issue()? {
                issued += 1;
            }
            hits += self.take(s, i)?;
        }
        if !s.pending.is_empty() || issued != USEFUL || s.current.ledger.published() != USEFUL {
            return Err("incomplete scanner generation".into());
        }
        Ok(hits)
    }
}

#[derive(Default)]
struct Samples {
    hits: u64,
    drain: Vec<u64>,
    first: Vec<u64>,
    window: Vec<u64>,
    intervals: Vec<(Instant, Instant)>,
}

impl Samples {
    fn measure(&mut self, s: &mut Scanner, next: &Replay) -> Result<()> {
        let window = Instant::now();
        while s.issue()? {}
        if s.pending.len() != s.depth()
            || s.lanes[0].pipe.outstanding() != s.depth()
            || s.lanes.iter().skip(1).any(|l| l.pipe.outstanding() != 0)
        {
            return Err("scanner cancellation requires full-size occupied slots".into());
        }
        let cancel = Instant::now();
        let drained = s.replace(next.work)?;
        self.hits += next.first(s)?;
        let first = cancel.elapsed().as_nanos() as u64;
        self.hits += next.rest(s)?;
        let end = Instant::now();
        self.window
            .push(end.duration_since(window).as_nanos() as u64);
        self.intervals.push((window, end));
        self.drain
            .push(drained.duration_since(cancel).as_nanos() as u64);
        self.first.push(first);
        Ok(())
    }
}

fn percentile(samples: &[u64], pct: usize) -> u64 {
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    sorted[(samples.len() * pct).div_ceil(100) - 1]
}

fn raw(samples: &[u64]) -> String {
    format!("{samples:?}").replace(' ', "")
}

// Paired workers rendezvous before every measured window. Losing either
// endpoint closes its channels, including on setup errors and unwinding.
struct Link {
    base: u32,
    tx: mpsc::Sender<usize>,
    rx: mpsc::Receiver<usize>,
}

impl Link {
    fn pair() -> [Self; 2] {
        let (a, from_a) = mpsc::channel();
        let (b, from_b) = mpsc::channel();
        [
            Self {
                base: BASES[0],
                tx: a,
                rx: from_b,
            },
            Self {
                base: BASES[1],
                tx: b,
                rx: from_a,
            },
        ]
    }

    fn ready(&self, index: usize) -> Result<()> {
        self.tx
            .send(index)
            .map_err(|_| "other scanner disconnected")?;
        let received = self
            .rx
            .recv_timeout(Duration::from_secs(120))
            .map_err(|e| e.to_string())?;
        if received != index {
            return Err("paired scanner schedule mismatch".into());
        }
        Ok(())
    }
}

fn compare(adapter: Option<&Adapter>, first: usize, link: Option<Link>) -> Result<[Samples; 2]> {
    let target = adapter.map_or("software", Adapter::pci);
    let base = link.as_ref().map_or(BASES[0], |l| l.base);
    let cpu = Instant::now();
    let replay = (0..=SWITCHES)
        .map(|i| Replay::new(i, first, base))
        .collect::<Result<Vec<_>>>()?;
    let oracle_ns = cpu.elapsed().as_nanos();
    let mut scanners = Vec::new();
    let mut runs = [Samples::default(), Samples::default()];
    for depth in DEPTHS {
        let mut s = Scanner::new(adapter, depth, replay[0].work)?;
        replay[0].first(&mut s)?;
        replay[0].rest(&mut s)?;
        let before = s.submissions();
        scanners.push((s, before));
    }
    for (i, next) in replay[1..].iter().enumerate() {
        for turn in 0..2 {
            let k = (i + turn) % 2;
            if let Some(sync) = &link {
                sync.ready(i * 2 + k)?;
            }
            runs[k].measure(&mut scanners[k].0, next)?;
        }
    }
    if runs[0].hits == 0 || runs[0].hits != runs[1].hits {
        return Err("different or empty scanner publications".into());
    }

    let published = SWITCHES * USEFUL;
    let useful = SWITCHES * (first + COUNT * (USEFUL - 1));
    for (k, (s, before)) in scanners.iter().enumerate() {
        let depth = s.depth();
        let r = &runs[k];
        let elapsed: u64 = r.window.iter().sum();
        let discarded = depth * SWITCHES;
        let submitted = s.submissions() - before;
        let uploads = SWITCHES * (1 + usize::from(first == SHORT));
        if !s.current.ledger.complete()
            || r.window.len() != SWITCHES
            || elapsed == 0
            || submitted != (published + discarded + uploads) as u64
        {
            return Err("incorrect scanner accounting".into());
        }
        println!(
            "PASS scanner_queue target={target} depth={depth} input=A pack={PACK} group={GROUP} old_nonces={COUNT} first_nonces={first} switches={SWITCHES} warm_generations=1 published={published} discarded={discarded} stale=0 missing=0 duplicate=0 table_uploads={uploads} submissions={submitted} useful_nonces={useful} hits={} oracle=cpu_precomputed oracle_ns={oracle_ns} elapsed_ns={elapsed} useful_per_s={:.2} drain_p50_ns={} drain_p95_ns={} first_p50_ns={} first_p95_ns={} drain_ns={} first_ns={} window_ns={}",
            r.hits,
            useful as f64 * 1e9 / elapsed as f64,
            percentile(&r.drain, 50),
            percentile(&r.drain, 95),
            percentile(&r.first, 50),
            percentile(&r.first, 95),
            raw(&r.drain),
            raw(&r.first),
            raw(&r.window),
        );
    }
    Ok(runs)
}

pub(super) fn run(arg: &str) -> Result<()> {
    let adapter = if arg == "--software" {
        None
    } else {
        std::env::var("GCL_REQUIRE_PCI").map_err(|_| "set GCL_REQUIRE_PCI to the target PCI")?;
        Some(Adapter::select(arg, Some(Backend::Vulkan))?)
    };
    compare(adapter.as_ref(), COUNT, None)?;
    compare(adapter.as_ref(), SHORT, None)?;
    Ok(())
}

fn check_pair(a: &str, b: &str, pin: Option<&str>, single: bool) -> Result<()> {
    if single {
        return Err("unset GCL_REQUIRE_PCI before using --pair".into());
    }
    if a.len() != 12 || b.len() != 12 || a.eq_ignore_ascii_case(b) {
        return Err("two distinct canonical PCI addresses required".into());
    }
    let key = format!("{a},{b}").to_ascii_lowercase();
    if pin != Some(&key) {
        return Err(format!("expected GCL_REQUIRE_PAIR={key}"));
    }
    Ok(())
}

pub(super) fn pair(a: &str, b: &str) -> Result<()> {
    check_pair(
        a,
        b,
        std::env::var("GCL_REQUIRE_PAIR").ok().as_deref(),
        std::env::var_os("GCL_REQUIRE_PCI").is_some(),
    )?;
    // Select both before launching threads. Each Adapter carries its own
    // immutable PCI pin into every Vulkan Context::open.
    let a = Adapter::select(a, Some(Backend::Vulkan))?;
    let b = Adapter::select(b, Some(Backend::Vulkan))?;
    if a.pci() == b.pci() {
        return Err("duplicate scanner adapter".into());
    }
    for first in [COUNT, SHORT] {
        paired_compare([Some(&a), Some(&b)], first)?;
    }
    Ok(())
}

fn paired_compare(adapters: [Option<&Adapter>; 2], first: usize) -> Result<()> {
    let [a, b] = adapters;
    let [left, right] = Link::pair();
    let (x, y) = thread::scope(|scope| {
        let x = scope.spawn(move || compare(a, first, Some(left)));
        let y = scope.spawn(move || compare(b, first, Some(right)));
        (x.join(), y.join())
    });
    let x = x.map_err(|_| "scanner A panicked")??;
    let y = y.map_err(|_| "scanner B panicked")??;
    let [a, b] = adapters.map(|a| a.map_or("software", Adapter::pci));
    for (k, depth) in DEPTHS.into_iter().enumerate() {
        let mut wall = Vec::with_capacity(SWITCHES);
        let mut overlap = 0;
        let mut common = Duration::ZERO;
        for (&(a0, a1), &(b0, b1)) in x[k].intervals.iter().zip(&y[k].intervals) {
            wall.push((a1.max(b1) - a0.min(b0)).as_nanos() as u64);
            let both = a1.min(b1).saturating_duration_since(a0.max(b0));
            overlap += usize::from(!both.is_zero());
            common += both;
        }
        let wall_ns: u64 = wall.iter().sum();
        if wall.len() != SWITCHES || wall_ns == 0 {
            return Err("invalid paired scanner intervals".into());
        }
        let useful = 2 * SWITCHES * (first + COUNT * (USEFUL - 1));
        println!(
            "PAIR scanner_queue a={a} b={b} base_a={:#010x} base_b={:#010x} depth={depth} first_nonces={first} switches={SWITCHES} wall_ns={wall_ns} host_overlap={} overlap_windows={overlap} overlap_ns={} useful_nonces={useful} useful_per_s={:.2} wall_samples_ns={}",
            BASES[0],
            BASES[1],
            usize::from(overlap > 0),
            common.as_nanos(),
            useful as f64 * 1e9 / wall_ns as f64,
            raw(&wall),
        );
    }
    Ok(())
}

const POOL_SWITCHES: usize = 8;
const POOL_DEPTH: usize = 2;

#[derive(Clone, Copy)]
struct Layout {
    workers: usize,
    width: usize,
    stride: usize,
}

impl Layout {
    fn new(workers: usize) -> Result<Self> {
        if workers == 0 {
            return Err("at least one scanner required".into());
        }
        // Bound the total CPU reference work. One complete mask word is
        // the smallest possible share per worker, even on very large hosts.
        let width = (COUNT / workers / 32).max(1) * 32;
        let stride = width * (USEFUL + POOL_DEPTH);
        let last = workers
            .checked_mul(stride)
            .and_then(|size| size.checked_add(7 * POOL_SWITCHES - 1));
        if last.is_none_or(|n| u32::try_from(n).is_err()) {
            return Err("scanner pool exhausts 32-bit nonce space".into());
        }
        Ok(Self {
            workers,
            width,
            stride,
        })
    }

    fn work(&self, worker: usize, step: usize) -> Result<Work> {
        if worker >= self.workers || step > POOL_SWITCHES {
            return Err("invalid scanner schedule".into());
        }
        Replay::work(
            step,
            self.width,
            (worker * self.stride) as u32,
            self.width,
            POOL_SWITCHES,
        )
    }
}

// Read every ready message before releasing any worker. Unlike a Barrier,
// dropping an endpoint (including on unwind) breaks the rendezvous.
fn coordinate(links: &[Link], steps: usize) -> Result<()> {
    for step in 1..=steps {
        for link in links {
            if link
                .rx
                .recv_timeout(Duration::from_secs(120))
                .map_err(|e| e.to_string())?
                != step
            {
                return Err("pool scanner schedule mismatch".into());
            }
        }
        for link in links {
            link.tx.send(step).map_err(|_| "pool scanner exited")?;
        }
    }
    Ok(())
}

fn together<T: Send>(
    workers: usize,
    steps: usize,
    work: impl Fn(usize, Link) -> Result<T> + Sync,
) -> Result<Vec<T>> {
    thread::scope(|scope| {
        let mut links = Vec::new();
        let mut handles = Vec::new();
        let mut errors = Vec::new();
        for index in 0..workers {
            let [host, worker] = Link::pair();
            let run = &work;
            match thread::Builder::new().spawn_scoped(scope, move || run(index, worker)) {
                Ok(handle) => {
                    handles.push(handle);
                    links.push(host);
                }
                Err(e) => {
                    errors.push(format!("scanner {index} spawn: {e}"));
                    break;
                }
            }
        }
        if errors.is_empty()
            && let Err(e) = coordinate(&links, steps)
        {
            errors.push(e);
        }
        // This must happen before any join, in particular on partial startup.
        drop(links);
        let mut results = Vec::new();
        for (index, handle) in handles.into_iter().enumerate() {
            match handle.join() {
                Ok(Ok(result)) => results.push(result),
                Ok(Err(e)) => errors.push(format!("scanner {index}: {e}")),
                Err(_) => errors.push(format!("scanner {index} panicked")),
            }
        }
        if errors.is_empty() {
            Ok(results)
        } else {
            Err(errors.join(", "))
        }
    })
}

struct WorkerRun {
    samples: Samples,
    submissions: u64,
    oracle_ns: u128,
}

fn pool_worker(
    adapter: Option<&Adapter>,
    layout: Layout,
    index: usize,
    link: Link,
) -> Result<WorkerRun> {
    let warm = Replay::prepare(layout.work(index, 0)?)?;
    let mut scanner = Scanner::new(adapter, POOL_DEPTH, warm.work)?;
    warm.first(&mut scanner)?;
    warm.rest(&mut scanner)?;
    drop(warm);
    let before = scanner.submissions();
    let mut samples = Samples::default();
    let mut oracle_ns = 0;
    for i in 1..=POOL_SWITCHES {
        let start = Instant::now();
        let next = Replay::prepare(layout.work(index, i)?)?;
        oracle_ns += start.elapsed().as_nanos();
        link.ready(2 * i - 1)?;
        samples.measure(&mut scanner, &next)?;
        // Keep the next CPU reference calculation out of every worker's window.
        link.ready(2 * i)?;
    }
    let submissions = scanner.submissions() - before;
    if !scanner.current.ledger.complete()
        || samples.intervals.len() != POOL_SWITCHES
        || submissions != ((USEFUL + POOL_DEPTH + 1) * POOL_SWITCHES) as u64
    {
        return Err("incomplete pool scanner accounting".into());
    }
    Ok(WorkerRun {
        samples,
        submissions,
        oracle_ns,
    })
}

fn wall_samples(runs: &[WorkerRun]) -> Result<Vec<u64>> {
    if runs.is_empty()
        || runs
            .iter()
            .any(|r| r.samples.intervals.len() != POOL_SWITCHES)
    {
        return Err("missing pool scanner intervals".into());
    }
    let mut wall = Vec::new();
    let mut previous = None;
    for i in 0..POOL_SWITCHES {
        let (mut start, mut end) = runs[0].samples.intervals[i];
        for run in runs {
            let (a, b) = run.samples.intervals[i];
            if b <= a {
                return Err("empty pool scanner window".into());
            }
            start = start.min(a);
            end = end.max(b);
        }
        if previous.is_some_and(|p| p > start) {
            return Err("overlapping scanner generations".into());
        }
        previous = Some(end);
        wall.push((end - start).as_nanos() as u64);
    }
    Ok(wall)
}

fn pool(workers: usize, physical: Option<&[Adapter]>) -> Result<()> {
    let layout = Layout::new(workers)?;
    if physical.is_some_and(|a| a.len() != workers) {
        return Err("incomplete pool adapter selection".into());
    }
    let runs = together(workers, POOL_SWITCHES * 2, |index, link| {
        pool_worker(physical.map(|a| &a[index]), layout, index, link)
    })?;
    let wall = wall_samples(&runs)?;
    let wall_ns: u64 = wall.iter().sum();
    let mut hits = 0;
    let mut submissions = 0;
    let width = layout.width;
    let published = POOL_SWITCHES * USEFUL;
    let discarded = POOL_SWITCHES * POOL_DEPTH;
    let useful = published as u64 * width as u64;
    for (i, r) in runs.iter().enumerate() {
        let target = physical.map_or("software", |a| a[i].pci());
        let s = &r.samples;
        let elapsed: u64 = s.window.iter().sum();
        hits += s.hits;
        submissions += r.submissions;
        println!(
            "WORKER scanner_queue index={i} target={target} base={:#010x} width={width} published={published} discarded={discarded} submissions={} useful_nonces={useful} hits={} oracle_ns={} elapsed_ns={elapsed} first_p95_ns={} window_ns={}",
            i * layout.stride,
            r.submissions,
            s.hits,
            r.oracle_ns,
            percentile(&s.first, 95),
            raw(&s.window)
        );
    }
    let useful = useful * workers as u64;
    println!(
        "PASS scanner_pool workers={workers} depth={POOL_DEPTH} pack={PACK} group={GROUP} width={width} stride={} switches={POOL_SWITCHES} published={} discarded={} stale=0 duplicate=0 missing=0 submissions={submissions} useful_nonces={useful} hits={hits} wall_ns={wall_ns} useful_per_s={:.2} wall_samples_ns={}",
        layout.stride,
        published * workers,
        discarded * workers,
        useful as f64 * 1e9 / wall_ns as f64,
        raw(&wall)
    );
    Ok(())
}

pub(super) fn command(args: &[String]) -> Result<()> {
    const USAGE: &str = "usage: scanner_queue --software | <PCI> | --pair <PCI-A> <PCI-B> | --pool <PCI> ... | --software-pool N";
    match args {
        [mode, a, b] if mode == "--pair" => pair(a, b),
        [mode, addresses @ ..] if mode == "--pool" => {
            gpu_compute_lab::scheduler::validate_pool_binding(addresses)?;
            Layout::new(addresses.len())?;
            let adapters = addresses
                .iter()
                .map(|p| Adapter::select(p, Some(Backend::Vulkan)))
                .collect::<Result<Vec<_>>>()?;
            pool(adapters.len(), Some(&adapters))
        }
        [mode, n] if mode == "--software-pool" => {
            if ["GCL_REQUIRE_PCI", "GCL_REQUIRE_PAIR", "GCL_REQUIRE_POOL"]
                .iter()
                .any(|key| std::env::var_os(key).is_some())
            {
                return Err("unset PCI, pair and pool pins for --software-pool".into());
            }
            pool(
                n.parse().map_err(|_| "expected positive scanner count")?,
                None,
            )
        }
        [arg] if arg == "--software" || !arg.starts_with('-') => run(arg),
        _ => Err(USAGE.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pools_partition_every_generation_including_cancelled_ranges() {
        assert!(Layout::new(0).is_err());
        assert!(Layout::new(usize::MAX).is_err());
        for n in [1, 2, 3, 17, 128, 8193] {
            let plan = Layout::new(n).unwrap();
            assert!(plan.width * n <= COUNT.max(n * 32));
            assert!(plan.work(n, 0).is_err());
            assert!(plan.work(0, POOL_SWITCHES + 1).is_err());
            for step in 0..=POOL_SWITCHES {
                let mut end = 7 * step;
                let head = plan.work(0, step).unwrap();
                if step != 0 {
                    assert_ne!(head.header, plan.work(0, step - 1).unwrap().header);
                }
                for index in 0..n {
                    let job = plan.work(index, step).unwrap();
                    assert_eq!(job.header, head.header);
                    assert_eq!(job.target, head.target);
                    for range in 0..job.ranges {
                        let (first, len) = job.span(range).unwrap();
                        assert_eq!(len, plan.width);
                        assert!(first as usize >= end);
                        end = first as usize + len;
                    }
                }
            }
        }
    }

    #[test]
    fn broken_pool_releases_peers_even_on_unwind() {
        let ready = together(3, 2, |idx, link| {
            link.ready(1)?;
            link.ready(2)?;
            Ok(idx)
        });
        assert_eq!(ready, Ok(vec![0, 1, 2]));
        for failure in 0..4 {
            let result = together(3, 2, |idx, link| {
                if idx == 2 && failure == 0 {
                    return Err("startup failure".into());
                }
                link.ready(1)?;
                if idx == 1 {
                    match failure {
                        1 => return Err("device lost".into()),
                        2 => return link.ready(123),
                        3 => panic!("test worker unwind"),
                        _ => {}
                    }
                }
                link.ready(2)
            });
            assert!(result.is_err());
        }
    }

    #[test]
    fn common_time_spans_all_workers_once() {
        let now = Instant::now();
        let worker = |offset: u64, len: u64| {
            let mut samples = Samples::default();
            for i in 0..POOL_SWITCHES {
                let t = now + Duration::from_nanos(i as u64 * 100 + offset);
                samples.intervals.push((t, t + Duration::from_nanos(len)));
            }
            WorkerRun {
                samples,
                submissions: 0,
                oracle_ns: 0,
            }
        };
        let runs = [worker(20, 3), worker(10, 30), worker(37, 5)];
        assert_eq!(wall_samples(&runs), Ok(vec![32; POOL_SWITCHES]));
        assert!(wall_samples(&[worker(0, 101)]).is_err());
        assert!(wall_samples(&[]).is_err());
    }

    fn job() -> Work {
        Work {
            generation: 7,
            header: template(),
            target: 0,
            base: 0,
            first: SHORT,
            width: COUNT,
            ranges: 3,
        }
    }

    #[test]
    fn pair_requires_ordered_pins_and_disjoint_nonce_spaces() {
        let a = "0000:01:00.0";
        let b = "0000:21:00.0";
        let key = format!("{a},{b}");
        assert!(check_pair(a, b, Some(&key), false).is_ok());
        assert!(check_pair(b, a, Some(&key), false).is_err());
        assert!(check_pair(a, a, Some(&format!("{a},{a}")), false).is_err());
        assert!(check_pair(a, b, Some(&key), true).is_err());
        assert!(check_pair(a, b, None, false).is_err());
        let end_offset = (SWITCHES * 7 + (USEFUL + 2) * COUNT) as u32;
        assert!(BASES[1] + end_offset < BASES[0]);
        assert!(BASES[0].checked_add(end_offset).is_some());
    }

    #[test]
    fn failed_peer_cannot_strand_another_scanner() {
        let [a, b] = Link::pair();
        drop(b);
        assert!(a.ready(0).is_err());
        let [a, b] = Link::pair();
        b.tx.send(9).unwrap();
        assert!(a.ready(10).is_err());
    }

    #[test]
    #[ignore = "requires an explicitly configured software Vulkan ICD"]
    fn software_pair_smoke() {
        paired_compare([None, None], SHORT).unwrap();
    }

    #[test]
    fn contiguous_short_then_full_ranges_allow_last_nonce() {
        let mut w = job();
        w.base = u32::MAX - (SHORT + 2 * COUNT - 1) as u32;
        assert_eq!(w.span(0).unwrap(), (w.base, SHORT));
        assert_eq!(w.span(1).unwrap(), (w.base + SHORT as u32, COUNT));
        assert_eq!(w.span(2).unwrap(), (u32::MAX - COUNT as u32 + 1, COUNT));
        assert!(w.span(3).is_err());
        w.base += 1;
        assert!(Task::new(w).is_err());
        w.ranges = usize::MAX;
        assert!(Task::new(w).is_err());
        w.ranges = 0;
        assert!(Task::new(w).is_err());
        w.ranges = 1;
        w.first = 0;
        assert!(Task::new(w).is_err());
    }

    #[test]
    fn old_attempt_duplicate_and_old_job_cannot_publish_identical_masks() {
        let mut task = Task::new(job()).unwrap();
        let bits = vec![0; SHORT / 32];
        let old = task.ledger.claim(0).unwrap().unwrap();
        assert_eq!(task.ledger.retire(0), 1);
        let current = task.ledger.claim(1).unwrap().unwrap();
        assert_eq!(old.index(), current.index());
        assert_ne!(old.attempt(), current.attempt());
        assert!(task.publish(&old, &bits, &bits, |_, _| panic!()).is_err());
        let mut damaged = bits.clone();
        damaged[SHORT / 32 - 1] = 1 << 31;
        assert!(
            task.publish(&current, &damaged, &bits, |_, _| panic!())
                .is_err()
        );
        assert!(task.publish(&current, &[], &[], |_, _| panic!()).is_err());
        let mut sent = 0;
        task.publish(&current, &bits, &bits, |_, _| sent += 1)
            .unwrap();
        assert!(
            task.publish(&current, &bits, &bits, |_, _| sent += 1)
                .is_err()
        );
        assert_eq!(sent, 1);
        let mut other = Task::new(job()).unwrap();
        let claim = other.ledger.claim(0).unwrap().unwrap();
        assert!(other.publish(&old, &bits, &bits, |_, _| panic!()).is_err());
        other.epoch.cancel();
        assert!(
            other
                .publish(&claim, &bits, &bits, |_, _| panic!())
                .is_err()
        );
        assert!(other.ledger.claim(0).unwrap().is_none());
    }

    #[test]
    fn mask_boundaries_and_percentiles() {
        let mut out = [0u32; 1];
        let mut packed = [0u32; 8];
        packed[0] = 1;
        packed[7] = 8;
        merge_masks(&packed, PACK, &mut out, |x| x).unwrap();
        assert_eq!(out, [0x8000_0001]);
        packed[7] = 16;
        assert!(merge_masks(&packed, PACK, &mut out, |x| x).is_err());
        assert_eq!(masks_for(&[0, 1, 2, 3], 4, 1), [3]);
        let samples: Vec<_> = (1..=100).rev().collect();
        assert_eq!(percentile(&samples, 50), 50);
        assert_eq!(percentile(&samples, 95), 95);
    }
}
