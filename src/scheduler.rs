//! One persistent queue per physical GPU, created and dropped on its own
//! thread. Only owned jobs and completion records cross thread boundaries.
use crate::{
    ComputeQueue,
    driver::{Adapter, Backend, Program},
    identity,
    vulkan::WaitPolicy,
};
use std::{
    collections::HashSet,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

mod adaptive;
use adaptive::{Feedback, WorkerQueue};
pub mod admission;
pub mod diagnostic;
pub mod ranges;
#[cfg(test)]
mod tests;
pub mod trace;
pub mod window;

type Result<T> = std::result::Result<T, String>;

/// One mining job (header and target). All clones are revoked together.
/// Create a fresh epoch for the next job, even if the header is reused.
#[derive(Clone, Debug)]
pub struct JobEpoch(Arc<Mutex<bool>>);

impl Default for JobEpoch {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(true)))
    }
}

impl JobEpoch {
    pub fn cancel(&self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = false;
    }

    pub fn is_current(&self) -> bool {
        self.0.lock().is_ok_and(|live| *live)
    }

    /// Serialize handing off a verified result with cancellation. Keep this
    /// callback short (e.g. a nonblocking enqueue). Do not reenter the epoch.
    /// A queued downstream consumer should recheck the epoch at its own gate.
    pub fn publish_if_current<T>(&self, publish: impl FnOnce() -> T) -> Option<T> {
        let live = self.0.lock().ok()?;
        (*live).then(publish)
    }
}

#[derive(Debug)]
pub struct Job {
    pub data: Vec<u32>,
    pub steps: u32,
}

#[derive(Debug)]
pub struct Completion {
    pub data: Vec<u32>,
    /// Index into Pool::devices(), independent of the CUDA/OpenCL ordinal.
    pub worker: usize,
    /// Original index of this call's first job. All jobs in the same
    /// host call share this index and the full timing interval. A stream
    /// worker may submit several GPU batches during one call.
    pub call_start: usize,
    /// Host interval of the complete queue call, including transfers.
    pub started: Instant,
    pub finished: Instant,
}

#[derive(Debug)]
pub struct Batch {
    /// One result per input, in the original order.
    pub jobs: Vec<Completion>,
    pub elapsed: Duration,
}

impl Batch {
    fn calls(&self) -> impl Iterator<Item = &Completion> {
        self.jobs
            .iter()
            .enumerate()
            .filter_map(|(i, j)| (i == j.call_start).then_some(j))
    }

    /// Number of completed queue calls, counting a grouped call once.
    pub fn host_calls(&self) -> usize {
        self.calls().count()
    }

    pub fn worker_calls(&self, worker: usize) -> usize {
        self.calls().filter(|j| j.worker == worker).count()
    }

    /// Overlap of host API calls. This is not a measurement of GPU occupancy.
    pub fn peak_host_calls(&self) -> usize {
        let mut edges = Vec::with_capacity(self.jobs.len() * 2);
        for job in self.calls() {
            if job.started < job.finished {
                edges.extend([(job.started, 1i64), (job.finished, -1)]);
            }
        }
        edges.sort_unstable(); // A finish comes before a simultaneous start.
        let mut now = 0;
        let mut peak = 0;
        for (_, delta) in edges {
            now += delta;
            peak = peak.max(now);
        }
        peak as usize
    }
}

#[derive(Clone, Debug)]
pub struct Device {
    /// One stable label per machine. PCI addresses are unique within a node.
    pub node: String,
    pub pci: String,
    pub backend: Backend,
}

/// Reject duplicate physical addresses even if selected via different APIs.
fn unique(pcis: impl IntoIterator<Item = String>) -> Result<()> {
    let mut seen = HashSet::new();
    for addr in pcis {
        let canonical = identity::canonical_pci(&addr)?;
        if !seen.insert(canonical.clone()) {
            return Err(format!("duplicate physical GPU {canonical}"));
        }
    }
    if seen.is_empty() {
        return Err("select at least one GPU".into());
    }
    Ok(())
}

fn check_pool_binding(pci: &[String], pin: &str, conflicting: bool) -> Result<()> {
    if conflicting {
        return Err("GCL_REQUIRE_POOL conflicts with a single GPU or pair binding".into());
    }
    unique(pci.iter().cloned())?;
    let mut pinned = pin.split(',');
    for addr in pci {
        let requested = pinned.next().ok_or("missing GPU in GCL_REQUIRE_POOL")?;
        identity::check_pin(requested, Some(addr))?;
    }
    if pinned.next().is_some() {
        return Err("extra GPU in GCL_REQUIRE_POOL".into());
    }
    Ok(())
}

/// Explicit, ordered physical device selection for pool workloads. Do not
/// infer additional adapters from vendor, local ordinal or display name.
pub fn validate_pool_binding(pci: &[String]) -> Result<()> {
    let pin = std::env::var("GCL_REQUIRE_POOL")
        .map_err(|_| "set GCL_REQUIRE_POOL to the ordered comma-separated PCI list")?;
    check_pool_binding(
        pci,
        &pin,
        ["GCL_REQUIRE_PCI", "GCL_REQUIRE_PAIR"]
            .iter()
            .any(|key| std::env::var_os(key).is_some()),
    )
}

/// Accept a list such as ["opencl@0000:01:00.0", "cuda@0000:21:00.0"].
/// No wildcard, implicit extra GPU or process-wide environment change.
pub fn select(specs: &[String]) -> Result<Vec<Adapter>> {
    let mut parsed = Vec::new();
    for spec in specs {
        let (mode, pci) = spec.split_once('@').unwrap_or(("auto", spec));
        let api = match mode {
            "auto" => None,
            "opencl" => Some(Backend::OpenCl),
            "cuda" => Some(Backend::Cuda),
            "vulkan" => Some(Backend::Vulkan),
            _ => return Err(format!("unknown backend {mode}")),
        };
        parsed.push((identity::canonical_pci(pci)?, api));
    }
    unique(parsed.iter().map(|(pci, _)| pci.clone()))?;
    if std::env::var_os("GCL_REQUIRE_POOL").is_some() {
        let addresses: Vec<_> = parsed.iter().map(|(pci, _)| pci.clone()).collect();
        validate_pool_binding(&addresses)?;
    }
    for (pci, _) in &parsed {
        identity::require_pci(Some(pci))?;
    }
    parsed
        .into_iter()
        .map(|(pci, api)| Adapter::select(&pci, api))
        .collect()
}

enum Event {
    Ready(usize, bool, Option<WaitPolicy>),
    Done {
        index: usize,
        worker: usize,
        steps: u32,
        data: Payload,
        started: Instant,
        finished: Instant,
    },
    Skipped(usize, usize),
    Failed(String),
}

// Keep the default single-job path free of extra heap allocations.
enum Payload {
    One(Vec<u32>),
    Many(Vec<Vec<u32>>),
}

impl Payload {
    fn jobs(&mut self) -> &mut [Vec<u32>] {
        match self {
            Self::One(job) => std::slice::from_mut(job),
            Self::Many(jobs) => jobs,
        }
    }
}

struct Work {
    index: usize,
    data: Payload,
    steps: u32,
    epoch: Option<JobEpoch>,
    wait_policy: Option<WaitPolicy>,
}

// On the first wave, split a short input proportionally to the remaining
// limits, reserving at least one job for each other idle worker. Later
// refills go to whichever worker finishes first, up to its full limit.
fn take_payload(
    todo: &mut std::vec::IntoIter<Job>,
    limit: usize,
    remaining_capacity: usize,
    reserve: usize,
) -> Option<(Payload, u32)> {
    let available = todo.len();
    let Job { data, steps } = todo.next()?;
    if limit == 1 {
        return Some((Payload::One(data), steps));
    }
    let share = if available < remaining_capacity {
        (available * limit)
            .div_ceil(remaining_capacity)
            .min(available - reserve)
    } else {
        limit
    };
    let extra = todo
        .as_slice()
        .iter()
        .take(share - 1)
        .take_while(|j| j.steps == steps)
        .count();
    if extra == 0 {
        return Some((Payload::One(data), steps));
    }
    let mut jobs = Vec::with_capacity(1 + extra);
    jobs.push(data);
    jobs.extend(todo.take(extra).map(|j| j.data));
    Some((Payload::Many(jobs), steps))
}

pub struct Pool {
    devices: Vec<Device>,
    words: usize,
    next: usize,
    can_batch: Vec<bool>,
    wait_policies: Vec<Option<WaitPolicy>>,
    limits: Vec<usize>,
    feedback: Vec<Option<Feedback>>,
    profile_steps: Option<u32>,
    managed: bool,
    tx: Vec<SyncSender<Work>>,
    events: Receiver<Event>,
    threads: Vec<JoinHandle<()>>,
    stopping: Arc<AtomicBool>,
}

fn devices(adapters: &[Adapter]) -> Vec<Device> {
    adapters
        .iter()
        .map(|a| Device {
            node: "local".into(),
            pci: a.pci().to_owned(),
            backend: a.backend(),
        })
        .collect()
}

impl Pool {
    /// Calibrate each selected Vulkan GPU on its owner thread. The selected
    /// pipelines and the resident buffers remain live in the returned pool.
    /// Reports are returned in adapter order even if startup finishes out of order.
    pub fn tuned_vulkan(adapters: Vec<Adapter>) -> Result<(Self, Vec<Calibration>)> {
        if adapters.iter().any(|a| a.backend() != Backend::Vulkan) {
            return Err("Vulkan calibration requires Vulkan adapters".into());
        }
        let (tx, rx) = mpsc::channel();
        let pool = Self::build(devices(&adapters), diagnostic::WORDS, move |i| {
            let mut q = adapters[i].vulkan_queue(diagnostic::WORDS)?;
            let table_words = q.check_residency()?;
            let tuning = q.tune()?;
            tx.send((
                i,
                Calibration {
                    device: q.info(),
                    table_words,
                    tuning,
                },
            ))
            .map_err(|_| "calibration receiver disconnected")?;
            Ok(Box::new(q))
        })?;
        let mut results: Vec<_> = rx.try_iter().collect();
        results.sort_by_key(|(i, _)| *i);
        if results.len() != pool.devices.len() {
            return Err("incomplete calibration".into());
        }
        Ok((pool, results.into_iter().map(|(_, c)| c).collect()))
    }

    pub fn new(adapters: Vec<Adapter>, words: usize) -> Result<Self> {
        Self::build(devices(&adapters), words, move |i| adapters[i].queue(words))
    }

    /// Build the supplied program once per selected adapter.
    ///
    /// # Safety
    /// The program must satisfy Adapter::queue_with_program's kernel ABI,
    /// memory safety and termination requirements for every selected API.
    pub unsafe fn with_program(
        adapters: Vec<Adapter>,
        words: usize,
        program: Program<'_>,
    ) -> Result<Self> {
        // SAFETY: same requirements. No SPIR-V binary provided here.
        unsafe { Self::with_program_spirv(adapters, words, program, None) }
    }

    /// Optional Vulkan implementation of the same application kernel.
    ///
    /// # Safety
    /// Each supplied implementation must follow the requirements of
    /// Adapter::queue_with_program or Adapter::vulkan_with_spirv respectively.
    pub unsafe fn with_program_spirv(
        adapters: Vec<Adapter>,
        words: usize,
        program: Program<'_>,
        spirv: Option<&[u8]>,
    ) -> Result<Self> {
        if spirv.is_none() && adapters.iter().any(|a| a.backend() == Backend::Vulkan) {
            return Err("Vulkan backend requires a SPIR-V kernel".into());
        }
        let spirv = spirv.map(<[u8]>::to_vec);
        let source = program.opencl.to_owned();
        let ptx = program.ptx.map(|p| p.to_owned());
        Self::build(devices(&adapters), words, move |i| {
            if adapters[i].backend() == Backend::Vulkan {
                let bytes = spirv.as_deref().ok_or("missing SPIR-V")?;
                // SAFETY: caller supplies a trusted implementation of this ABI.
                return Ok(Box::new(unsafe {
                    adapters[i].vulkan_with_spirv(words, bytes)?
                }));
            }
            let p = Program {
                opencl: &source,
                ptx: ptx.as_deref(),
            };
            // SAFETY: validated by the caller. Code storage lives until compilation returns.
            unsafe { adapters[i].queue_with_program(words, p) }
        })
    }
    pub fn devices(&self) -> &[Device] {
        &self.devices
    }

    /// Set one upper bound in device order. Default is one. A queue that
    /// does not advertise native batching always receives one job at a time.
    /// Validate all limits before changing the pool's active configuration.
    pub fn set_batch_limits(&mut self, limits: &[usize]) -> Result<()> {
        if self.managed {
            return Err("streaming pools manage their own per-device limits".into());
        }
        if self.tx.is_empty() {
            return Err("GPU pool closed".into());
        }
        if limits.len() != self.devices.len() {
            return Err("expected one batch limit per worker".into());
        }
        for (worker, &limit) in limits.iter().enumerate() {
            if !(1..=8).contains(&limit) || self.words > (64 << 20) / size_of::<u32>() / limit {
                return Err(format!(
                    "worker {worker}: batch limit requires 1..=8 jobs and at most 64 MiB"
                ));
            }
        }
        for (worker, &limit) in limits.iter().enumerate() {
            self.limits[worker] = if self.can_batch[worker] { limit } else { 1 };
        }
        Ok(())
    }

    /// For application-supplied transports. The factory runs on the owning
    /// thread and must confirm each physical identity before returning.
    /// No queue or GPU handle crosses threads. All devices must implement
    /// exactly the same computation for one job.
    pub fn build<F>(devices: Vec<Device>, words: usize, create: F) -> Result<Self>
    where
        F: Fn(usize) -> Result<Box<dyn ComputeQueue>> + Send + Sync + 'static,
    {
        Self::build_workers(devices, words, move |i| create(i).map(WorkerQueue::Direct))
    }

    fn build_workers<F>(mut devices: Vec<Device>, words: usize, create: F) -> Result<Self>
    where
        F: Fn(usize) -> Result<WorkerQueue> + Send + Sync + 'static,
    {
        if devices.is_empty() {
            return Err("select at least one GPU".into());
        }
        let mut seen = HashSet::new();
        for d in &mut devices {
            if d.node.trim().is_empty() || d.node.trim() != d.node {
                return Err("invalid node name".into());
            }
            d.pci = identity::canonical_pci(&d.pci)?;
            if !seen.insert((d.node.to_ascii_lowercase(), d.pci.clone())) {
                return Err(format!("duplicate physical GPU {} {}", d.node, d.pci));
            }
        }
        if !(1..=16_777_216).contains(&words) {
            return Err("invalid queue word count".into());
        }
        let (responses, events) = mpsc::channel();
        let mut pool = Self {
            can_batch: vec![false; devices.len()],
            wait_policies: vec![None; devices.len()],
            limits: vec![1; devices.len()],
            feedback: vec![None; devices.len()],
            profile_steps: None,
            managed: false,
            devices,
            words,
            next: 0,
            tx: Vec::new(),
            events,
            threads: Vec::new(),
            stopping: Arc::new(AtomicBool::new(false)),
        };
        let factory = Arc::new(create);
        for (worker, device) in pool.devices.iter().enumerate() {
            let (tx, rx) = mpsc::sync_channel::<Work>(1);
            let ready = responses.clone();
            let factory = Arc::clone(&factory);
            let stop = Arc::clone(&pool.stopping);
            let pci = format!("{} {}", device.node, device.pci);
            let handle = thread::Builder::new()
                .name(format!("gpu-{pci}"))
                .spawn(move || {
                    let outcome = catch_unwind(AssertUnwindSafe(|| -> Result<()> {
                        let mut queue = factory(worker)?;
                        drop(factory);
                        if ready
                            .send(Event::Ready(
                                worker,
                                queue.supports_batch(),
                                queue.wait_policy(),
                            ))
                            .is_err()
                        {
                            return Ok(());
                        }
                        while let Ok(Work {
                            index,
                            mut data,
                            steps,
                            epoch,
                            wait_policy,
                        }) = rx.recv()
                        {
                            if stop.load(Ordering::Acquire) {
                                break;
                            }
                            if epoch.as_ref().is_some_and(|e| !e.is_current()) {
                                if ready.send(Event::Skipped(index, worker)).is_err() {
                                    break;
                                }
                                continue;
                            }
                            let started = Instant::now();
                            let complete = queue
                                .run(&mut data, steps, epoch.as_ref(), wait_policy)
                                .map_err(|e| format!("job {index}: {e}"))?;
                            if !complete {
                                if ready.send(Event::Skipped(index, worker)).is_err() {
                                    break;
                                }
                                continue;
                            }
                            let finished = Instant::now();
                            if ready
                                .send(Event::Done {
                                    index,
                                    worker,
                                    steps,
                                    data,
                                    started,
                                    finished,
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                        Ok(())
                    }));
                    let failure = match outcome {
                        Ok(Ok(())) => return,
                        Ok(Err(e)) => e,
                        Err(_) => "queue worker panicked".into(),
                    };
                    stop.store(true, Ordering::Release);
                    let _ = ready.send(Event::Failed(format!("PCI {pci}: {failure}")));
                })
                .map_err(|e| format!("creating queue thread: {e}"))?;
            pool.tx.push(tx);
            pool.threads.push(handle);
        }
        drop(responses);
        // Do not submit any work until every context and program is ready.
        for _ in 0..pool.devices.len() {
            match pool.receive()? {
                Event::Ready(worker, can_batch, policy) => {
                    pool.can_batch[worker] = can_batch;
                    pool.wait_policies[worker] = policy;
                }
                _ => return Err("early completion during initialization".into()),
            }
        }
        Ok(pool)
    }
    fn receive(&self) -> Result<Event> {
        match self.events.recv() {
            Ok(Event::Failed(e)) => Err(e),
            Ok(event) => Ok(event),
            Err(_) => Err("all GPU workers disconnected".into()),
        }
    }

    /// Validate the entire batch before dispatch. At most one outstanding
    /// call per device. Faster workers pull more jobs as they finish. Failed
    /// execution shuts the pool down without retrying or returning partial data.
    pub fn execute(&mut self, jobs: Vec<Job>) -> Result<Batch> {
        self.run(jobs, None)?
            .ok_or_else(|| "unexpected cancellation".into())
    }

    /// Stop refilling when the job changes. Drain at most one outstanding
    /// call per GPU before returning None. GPU errors still close the pool.
    /// A returned batch may expire during verification. Use the same epoch's
    /// publish_if_current at the final handoff.
    pub fn execute_current(&mut self, jobs: Vec<Job>, epoch: &JobEpoch) -> Result<Option<Batch>> {
        self.run(jobs, Some(epoch))
    }

    fn run(&mut self, jobs: Vec<Job>, epoch: Option<&JobEpoch>) -> Result<Option<Batch>> {
        if self.tx.is_empty() {
            return Err("GPU pool closed".into());
        }
        if jobs.is_empty() {
            return Err("empty batch".into());
        }
        for (index, j) in jobs.iter().enumerate() {
            if j.data.len() != self.words || !(1..=4096).contains(&j.steps) {
                return Err(format!(
                    "job {index}: expected {} words and 1..=4096 steps",
                    self.words
                ));
            }
        }
        if epoch.is_some_and(|e| !e.is_current()) {
            return Ok(None);
        }
        let outcome = self.dispatch(jobs, epoch);
        if outcome.is_err() {
            self.shutdown();
        }
        outcome
    }

    fn dispatch(&mut self, jobs: Vec<Job>, epoch: Option<&JobEpoch>) -> Result<Option<Batch>> {
        let start = Instant::now();
        let count = jobs.len();
        let mut todo = jobs.into_iter();
        let mut slots = vec![None; self.tx.len()];
        let mut results: Vec<Option<Completion>> = (0..count).map(|_| None).collect();
        let mut send = |worker: usize,
                        capacity: usize,
                        reserve: usize,
                        limit: usize,
                        slots: &mut [Option<(usize, usize)>]|
         -> Result<usize> {
            if self.stopping.load(Ordering::Acquire) || epoch.is_some_and(|e| !e.is_current()) {
                return Ok(0);
            }
            let index = count - todo.len();
            // A measured plan applies only to the calibrated workload.
            let limit = match (self.profile_steps, todo.as_slice().first()) {
                (Some(steps), Some(job)) if steps != job.steps => 1,
                _ => limit,
            };
            if let Some((data, steps)) = take_payload(&mut todo, limit, capacity, reserve) {
                let end = count - todo.len();
                if slots[worker].replace((index, end)).is_some() {
                    return Err("worker already occupied".into());
                }
                self.tx[worker]
                    .send(Work {
                        index,
                        data,
                        steps,
                        epoch: epoch.cloned(),
                        wait_policy: self.wait_policies[worker],
                    })
                    .map_err(|_| format!("worker {worker} disconnected"))?;
                return Ok(1);
            }
            Ok(0)
        };
        // Rotate short batches instead of always starting on the first GPU.
        let n = self.tx.len();
        let mut pending = 0;
        let first = count.min(n);
        let mut capacity = (0..first).map(|i| self.limits[(self.next + i) % n]).sum();
        for i in 0..first {
            let worker = (self.next + i) % n;
            pending += send(
                worker,
                capacity,
                first - i - 1,
                self.limits[worker],
                &mut slots,
            )?;
            capacity -= self.limits[worker];
        }
        self.next = (self.next + pending) % n;
        while pending != 0 {
            let (index, worker, done) = match self.receive()? {
                Event::Done {
                    index,
                    worker,
                    steps,
                    data,
                    started,
                    finished,
                } => (index, worker, Some((data, steps, started, finished))),
                Event::Skipped(index, worker) => (index, worker, None),
                _ => return Err("unexpected worker readiness".into()),
            };
            pending -= 1;
            let (expected, end) = slots
                .get_mut(worker)
                .and_then(Option::take)
                .ok_or("completion from idle or unknown worker")?;
            if index != expected
                || end > count
                || index >= end
                || results[index..end].iter().any(Option::is_some)
            {
                return Err("mismatched or duplicate queue completion".into());
            }
            if let Some((mut data, steps, started, finished)) = done {
                let jobs = data.jobs();
                if jobs.len() != end - index || jobs.iter().any(|j| j.len() != self.words) {
                    return Err("queue returned an invalid batch shape".into());
                }
                if let Some(policy) = self.feedback[worker].as_mut()
                    && self.profile_steps == Some(steps)
                {
                    policy.observe(&mut self.limits[worker], jobs.len(), finished - started);
                }
                for (slot, job) in results[index..end].iter_mut().zip(jobs) {
                    *slot = Some(Completion {
                        data: std::mem::take(job),
                        worker,
                        call_start: index,
                        started,
                        finished,
                    });
                }
            }
            pending += send(worker, 0, 0, self.limits[worker], &mut slots)?;
        }
        if epoch.is_some_and(|e| !e.is_current()) {
            return Ok(None);
        }
        Ok(Some(Batch {
            jobs: results
                .into_iter()
                .collect::<Option<_>>()
                .ok_or("incomplete batch")?,
            elapsed: start.elapsed(),
        }))
    }
    fn shutdown(&mut self) {
        self.stopping.store(true, Ordering::Release);
        self.tx.clear();
        for worker in self.threads.drain(..) {
            let _ = worker.join();
        }
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[derive(Debug)]
pub struct Calibration {
    pub device: String,
    pub table_words: usize,
    pub tuning: crate::vulkan::Tuning,
}
